use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use postgres_types::{FromSql, Kind, Type};
use serde_json::{json, Value};
use std::error::Error;
use std::net::{Ipv4Addr, Ipv6Addr};
use uuid::Uuid;

/// Flexible PostgreSQL cell value decoder returning JSON-friendly values
/// for virtually any built-in or custom PostgreSQL type (including exact binary NUMERIC,
/// JSONB, UUID, arrays, enums, domains, dates/timestamps, intervals, inet, bytea, etc.).
#[derive(Debug, Clone)]
pub struct PgCellValue(pub Value);

impl<'a> FromSql<'a> for PgCellValue {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(PgCellValue(decode_binary(ty, raw)))
    }

    fn from_sql_null(_ty: &Type) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(PgCellValue(Value::Null))
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }
}

fn pg_epoch_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()
}

fn pg_epoch_datetime() -> NaiveDateTime {
    pg_epoch_date().and_hms_opt(0, 0, 0).unwrap()
}

pub fn decode_binary(ty: &Type, raw: &[u8]) -> Value {
    match *ty {
        Type::BOOL => {
            if raw.len() == 1 {
                Value::Bool(raw[0] != 0)
            } else {
                fallback_value(raw)
            }
        }
        Type::INT2 => read_i16(raw)
            .map(|v| json!(v))
            .unwrap_or_else(|| fallback_value(raw)),
        Type::INT4 => read_i32(raw)
            .map(|v| json!(v))
            .unwrap_or_else(|| fallback_value(raw)),
        Type::INT8 => read_i64(raw)
            .map(|v| {
                // Keep precision safe for JS (> 2^53 - 1 serialized as string)
                if v.abs() > 9_007_199_254_740_991 {
                    Value::String(v.to_string())
                } else {
                    json!(v)
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::OID | Type::XID | Type::CID => read_u32(raw)
            .map(|v| json!(v))
            .unwrap_or_else(|| fallback_value(raw)),
        Type::FLOAT4 => read_i32(raw)
            .map(|b| {
                let f = f32::from_bits(b as u32);
                if f.is_finite() {
                    json!(f)
                } else {
                    Value::String(f.to_string())
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::FLOAT8 => read_i64(raw)
            .map(|b| {
                let f = f64::from_bits(b as u64);
                if f.is_finite() {
                    json!(f)
                } else {
                    Value::String(f.to_string())
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::NUMERIC => Value::String(decode_pg_numeric(raw)),
        Type::MONEY => read_i64(raw)
            .map(|cents| {
                let neg = cents < 0;
                let abs = (cents as i128).abs();
                let dollars = abs / 100;
                let frac = abs % 100;
                Value::String(format!(
                    "{}${}.{:02}",
                    if neg { "-" } else { "" },
                    dollars,
                    frac
                ))
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::TEXT
        | Type::VARCHAR
        | Type::BPCHAR
        | Type::NAME
        | Type::UNKNOWN
        | Type::XML
        | Type::CHAR => match std::str::from_utf8(raw) {
            Ok(s) => Value::String(s.to_string()),
            Err(_) => Value::String(format!("\\x{}", hex::encode(raw))),
        },
        Type::JSON => std::str::from_utf8(raw)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| fallback_value(raw)),
        Type::JSONB => {
            if !raw.is_empty() && raw[0] == 1 {
                let body = &raw[1..];
                std::str::from_utf8(body)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or_else(|| fallback_value(body))
            } else {
                fallback_value(raw)
            }
        }
        Type::UUID => {
            if raw.len() == 16 {
                Uuid::from_slice(raw)
                    .map(|u| Value::String(u.to_string()))
                    .unwrap_or_else(|_| fallback_value(raw))
            } else {
                fallback_value(raw)
            }
        }
        Type::BYTEA => Value::String(format!("\\x{}", hex::encode(raw))),
        Type::DATE => read_i32(raw)
            .map(|days| {
                if days == i32::MAX {
                    Value::String("infinity".into())
                } else if days == i32::MIN {
                    Value::String("-infinity".into())
                } else {
                    let d = pg_epoch_date() + Duration::days(days as i64);
                    Value::String(d.format("%Y-%m-%d").to_string())
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::TIME => read_i64(raw)
            .map(|micros| {
                let secs = (micros / 1_000_000).rem_euclid(86_400) as u32;
                let sub_micros = (micros.rem_euclid(1_000_000)) as u32;
                if let Some(t) = NaiveTime::from_num_seconds_from_midnight_opt(secs, sub_micros * 1_000) {
                    if sub_micros == 0 {
                        Value::String(t.format("%H:%M:%S").to_string())
                    } else {
                        Value::String(t.format("%H:%M:%S%.6f").to_string())
                    }
                } else {
                    fallback_value(raw)
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::TIMETZ => {
            if raw.len() == 12 {
                let micros = i64::from_be_bytes(raw[0..8].try_into().unwrap());
                let tz_offset_west = i32::from_be_bytes(raw[8..12].try_into().unwrap());
                let secs = (micros / 1_000_000).rem_euclid(86_400) as u32;
                let sub_micros = (micros.rem_euclid(1_000_000)) as u32;
                let offset_east = -tz_offset_west;
                let sign = if offset_east >= 0 { '+' } else { '-' };
                let abs_off = offset_east.abs();
                let oh = abs_off / 3600;
                let om = (abs_off % 3600) / 60;
                if let Some(t) = NaiveTime::from_num_seconds_from_midnight_opt(secs, sub_micros * 1_000) {
                    Value::String(format!("{}{}{:02}:{:02}", t.format("%H:%M:%S"), sign, oh, om))
                } else {
                    fallback_value(raw)
                }
            } else {
                fallback_value(raw)
            }
        }
        Type::TIMESTAMP => read_i64(raw)
            .map(|micros| {
                if micros == i64::MAX {
                    Value::String("infinity".into())
                } else if micros == i64::MIN {
                    Value::String("-infinity".into())
                } else {
                    let dt = pg_epoch_datetime() + Duration::microseconds(micros);
                    if micros.rem_euclid(1_000_000) == 0 {
                        Value::String(dt.format("%Y-%m-%d %H:%M:%S").to_string())
                    } else {
                        Value::String(dt.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
                    }
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::TIMESTAMPTZ => read_i64(raw)
            .map(|micros| {
                if micros == i64::MAX {
                    Value::String("infinity".into())
                } else if micros == i64::MIN {
                    Value::String("-infinity".into())
                } else {
                    let dt = DateTime::<Utc>::from_naive_utc_and_offset(
                        pg_epoch_datetime() + Duration::microseconds(micros),
                        Utc,
                    );
                    if micros.rem_euclid(1_000_000) == 0 {
                        Value::String(dt.format("%Y-%m-%d %H:%M:%S+00").to_string())
                    } else {
                        Value::String(dt.format("%Y-%m-%d %H:%M:%S%.3f+00").to_string())
                    }
                }
            })
            .unwrap_or_else(|| fallback_value(raw)),
        Type::INTERVAL => {
            if raw.len() == 16 {
                let micros = i64::from_be_bytes(raw[0..8].try_into().unwrap());
                let days = i32::from_be_bytes(raw[8..12].try_into().unwrap());
                let months = i32::from_be_bytes(raw[12..16].try_into().unwrap());
                Value::String(format_interval(months, days, micros))
            } else {
                fallback_value(raw)
            }
        }
        Type::INET | Type::CIDR => decode_inet(raw).unwrap_or_else(|| fallback_value(raw)),
        Type::TID => {
            if raw.len() == 6 {
                let block = u32::from_be_bytes(raw[0..4].try_into().unwrap());
                let offset = u16::from_be_bytes(raw[4..6].try_into().unwrap());
                Value::String(format!("({},{})", block, offset))
            } else {
                fallback_value(raw)
            }
        }
        ref other => match other.kind() {
            Kind::Enum(_) => fallback_value(raw),
            Kind::Domain(inner) => decode_binary(inner, raw),
            Kind::Array(elem_ty) => decode_array(elem_ty, raw).unwrap_or_else(|| fallback_value(raw)),
            _ => {
                if other.name() == "citext" || other.name() == "regclass" || other.name() == "regtype" {
                    fallback_value(raw)
                } else {
                    fallback_value(raw)
                }
            }
        },
    }
}

fn read_i16(raw: &[u8]) -> Option<i16> {
    if raw.len() == 2 {
        Some(i16::from_be_bytes(raw.try_into().ok()?))
    } else {
        None
    }
}

fn read_i32(raw: &[u8]) -> Option<i32> {
    if raw.len() == 4 {
        Some(i32::from_be_bytes(raw.try_into().ok()?))
    } else {
        None
    }
}

fn read_u32(raw: &[u8]) -> Option<u32> {
    if raw.len() == 4 {
        Some(u32::from_be_bytes(raw.try_into().ok()?))
    } else {
        None
    }
}

fn read_i64(raw: &[u8]) -> Option<i64> {
    if raw.len() == 8 {
        Some(i64::from_be_bytes(raw.try_into().ok()?))
    } else {
        None
    }
}

fn fallback_value(raw: &[u8]) -> Value {
    match std::str::from_utf8(raw) {
        Ok(s) if !s.bytes().any(|b| b == 0 || (b < 0x09 && b != 0)) => {
            Value::String(s.to_string())
        }
        _ => Value::String(format!("\\x{}", hex::encode(raw))),
    }
}

/// Exact PostgreSQL binary NUMERIC decoder (base-10000 wire representation).
pub fn decode_pg_numeric(raw: &[u8]) -> String {
    if raw.len() < 8 {
        return format!("\\x{}", hex::encode(raw));
    }
    let ndigits = u16::from_be_bytes([raw[0], raw[1]]) as usize;
    let weight = i16::from_be_bytes([raw[2], raw[3]]) as i32;
    let sign = u16::from_be_bytes([raw[4], raw[5]]);
    let dscale = u16::from_be_bytes([raw[6], raw[7]]) as usize;

    match sign {
        0xC000 => return "NaN".into(),
        0xD000 => return "Infinity".into(),
        0xF000 => return "-Infinity".into(),
        _ => {}
    }

    if raw.len() < 8 + ndigits * 2 {
        return format!("\\x{}", hex::encode(raw));
    }

    let mut digits = Vec::with_capacity(ndigits);
    for idx in 0..ndigits {
        let off = 8 + idx * 2;
        digits.push(u16::from_be_bytes([raw[off], raw[off + 1]]));
    }

    if ndigits == 0 {
        if dscale == 0 {
            return "0".into();
        }
        return format!("0.{}", "0".repeat(dscale));
    }

    let mut out = String::new();
    if sign == 0x4000 {
        out.push('-');
    }

    // Integer part: groups from index 0..=weight
    if weight < 0 {
        out.push('0');
    } else {
        for g in 0..=weight as usize {
            let val = if g < digits.len() { digits[g] } else { 0 };
            if g == 0 {
                out.push_str(&val.to_string());
            } else {
                out.push_str(&format!("{:04}", val));
            }
        }
    }

    if dscale > 0 {
        out.push('.');
        let mut frac = String::new();
        // Leading zero groups if weight < -1
        if weight < -1 {
            let zero_groups = (-weight - 1) as usize;
            for _ in 0..zero_groups {
                frac.push_str("0000");
                if frac.len() >= dscale {
                    break;
                }
            }
        }
        // Fractional digit groups
        let start_idx = if weight < 0 { 0 } else { (weight + 1) as usize };
        for g in start_idx..digits.len() {
            frac.push_str(&format!("{:04}", digits[g]));
            if frac.len() >= dscale {
                break;
            }
        }
        while frac.len() < dscale {
            frac.push('0');
        }
        frac.truncate(dscale);
        out.push_str(&frac);
    }

    out
}

fn format_interval(months: i32, days: i32, micros: i64) -> String {
    let mut parts = Vec::new();
    let years = months / 12;
    let rem_months = months % 12;
    if years != 0 {
        parts.push(format!("{} {}", years, if years.abs() == 1 { "year" } else { "years" }));
    }
    if rem_months != 0 {
        parts.push(format!(
            "{} {}",
            rem_months,
            if rem_months.abs() == 1 { "mon" } else { "mons" }
        ));
    }
    if days != 0 {
        parts.push(format!("{} {}", days, if days.abs() == 1 { "day" } else { "days" }));
    }
    if micros != 0 || parts.is_empty() {
        let sign = if micros < 0 { "-" } else { "" };
        let abs = micros.abs();
        let total_secs = abs / 1_000_000;
        let rem_micros = abs % 1_000_000;
        let h = total_secs / 3600;
        let m = (total_secs % 3600) / 60;
        let s = total_secs % 60;
        if rem_micros == 0 {
            parts.push(format!("{}{:02}:{:02}:{:02}", sign, h, m, s));
        } else {
            parts.push(format!("{}{:02}:{:02}:{:02}.{:06}", sign, h, m, s, rem_micros));
        }
    }
    parts.join(" ")
}

fn decode_inet(raw: &[u8]) -> Option<Value> {
    if raw.len() < 4 {
        return None;
    }
    let family = raw[0];
    let bits = raw[1];
    let is_cidr = raw[2] != 0;
    let nb = raw[3] as usize;
    if raw.len() < 4 + nb {
        return None;
    }
    let addr_bytes = &raw[4..4 + nb];
    if family == 2 && nb == 4 {
        let ip = Ipv4Addr::new(addr_bytes[0], addr_bytes[1], addr_bytes[2], addr_bytes[3]);
        if is_cidr || bits != 32 {
            Some(Value::String(format!("{}/{}", ip, bits)))
        } else {
            Some(Value::String(ip.to_string()))
        }
    } else if family == 3 && nb == 16 {
        let octets: [u8; 16] = addr_bytes.try_into().ok()?;
        let ip = Ipv6Addr::from(octets);
        if is_cidr || bits != 128 {
            Some(Value::String(format!("{}/{}", ip, bits)))
        } else {
            Some(Value::String(ip.to_string()))
        }
    } else {
        None
    }
}

fn decode_array(elem_ty: &Type, raw: &[u8]) -> Option<Value> {
    if raw.len() < 12 {
        return None;
    }
    let ndim = i32::from_be_bytes(raw[0..4].try_into().ok()?) as usize;
    // raw[4..8] = has_null flags
    // raw[8..12] = elem_oid
    if ndim == 0 {
        return Some(Value::Array(Vec::new()));
    }
    let mut pos = 12usize;
    let mut dims = Vec::with_capacity(ndim);
    for _ in 0..ndim {
        if pos + 8 > raw.len() {
            return None;
        }
        let d = i32::from_be_bytes(raw[pos..pos + 4].try_into().ok()?) as usize;
        dims.push(d);
        pos += 8; // dim + lower bound
    }
    fn read_dim(
        elem_ty: &Type,
        raw: &[u8],
        pos: &mut usize,
        dims: &[usize],
    ) -> Option<Value> {
        if dims.is_empty() {
            if *pos + 4 > raw.len() {
                return None;
            }
            let elem_len = i32::from_be_bytes(raw[*pos..*pos + 4].try_into().ok()?);
            *pos += 4;
            if elem_len < 0 {
                return Some(Value::Null);
            }
            let len = elem_len as usize;
            if *pos + len > raw.len() {
                return None;
            }
            let val = decode_binary(elem_ty, &raw[*pos..*pos + len]);
            *pos += len;
            Some(val)
        } else {
            let mut arr = Vec::with_capacity(dims[0]);
            for _ in 0..dims[0] {
                arr.push(read_dim(elem_ty, raw, pos, &dims[1..])?);
            }
            Some(Value::Array(arr))
        }
    }
    read_dim(elem_ty, raw, &mut pos, &dims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_numeric_values() {
        // 12345.67 -> ndigits=3, weight=1, sign=0, dscale=2, digits=[1, 2345, 6700]
        let mut raw = Vec::new();
        raw.extend_from_slice(&3u16.to_be_bytes());
        raw.extend_from_slice(&1i16.to_be_bytes());
        raw.extend_from_slice(&0x0000u16.to_be_bytes());
        raw.extend_from_slice(&2u16.to_be_bytes());
        raw.extend_from_slice(&1u16.to_be_bytes());
        raw.extend_from_slice(&2345u16.to_be_bytes());
        raw.extend_from_slice(&6700u16.to_be_bytes());
        assert_eq!(decode_pg_numeric(&raw), "12345.67");

        // -0.005 -> ndigits=1, weight=-1, sign=0x4000, dscale=3, digits=[50]
        let mut neg = Vec::new();
        neg.extend_from_slice(&1u16.to_be_bytes());
        neg.extend_from_slice(&(-1i16).to_be_bytes());
        neg.extend_from_slice(&0x4000u16.to_be_bytes());
        neg.extend_from_slice(&3u16.to_be_bytes());
        neg.extend_from_slice(&50u16.to_be_bytes());
        assert_eq!(decode_pg_numeric(&neg), "-0.005");

        // NaN
        let mut nan = Vec::new();
        nan.extend_from_slice(&0u16.to_be_bytes());
        nan.extend_from_slice(&0i16.to_be_bytes());
        nan.extend_from_slice(&0xC000u16.to_be_bytes());
        nan.extend_from_slice(&0u16.to_be_bytes());
        assert_eq!(decode_pg_numeric(&nan), "NaN");

        // 0.00
        let mut zero = Vec::new();
        zero.extend_from_slice(&0u16.to_be_bytes());
        zero.extend_from_slice(&0i16.to_be_bytes());
        zero.extend_from_slice(&0x0000u16.to_be_bytes());
        zero.extend_from_slice(&2u16.to_be_bytes());
        assert_eq!(decode_pg_numeric(&zero), "0.00");
    }
}
