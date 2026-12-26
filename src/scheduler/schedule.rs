//! Expressões cron no formato Unix (5 campos: min hora dia mês dia-da-semana) com fuso horário.
//!
//! O crate `cron` usa 6/7 campos (com segundos) e numera o dia da semana de 1 (domingo) a 7.
//! No cron Unix, 0/7 = domingo e 1 = segunda. Para não rodar "dias úteis" (`1-5`) de domingo a
//! quinta, os números do 5º campo são traduzidos para nomes (`MON-FRI`) antes da conversão.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use cron::Schedule;

const DOW: [&str; 8] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];

pub fn parse(expr: &str) -> Result<Schedule, String> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err("expressão cron deve ter 5 campos: minuto hora dia mês dia-da-semana".into());
    }
    let dow = translate_dow(fields[4])?;
    let full = format!("0 {} {} {} {} {}", fields[0], fields[1], fields[2], fields[3], dow);
    Schedule::from_str(&full).map_err(|e| format!("expressão cron inválida: {e}"))
}

fn translate_dow(field: &str) -> Result<String, String> {
    let map = |tok: &str| -> Result<String, String> {
        match tok.parse::<usize>() {
            Ok(n) if n < DOW.len() => Ok(DOW[n].to_string()),
            Ok(_) => Err(format!("dia da semana fora de 0-7: {tok}")),
            Err(_) => Ok(tok.to_string()), // '*', '?', nomes (MON) etc.
        }
    };
    field
        .split(',')
        .map(|part| {
            let (range, step) = match part.split_once('/') {
                Some((r, s)) => (r, Some(s)),
                None => (part, None),
            };
            let range = range.split('-').map(map).collect::<Result<Vec<_>, _>>()?.join("-");
            Ok(match step {
                Some(s) => format!("{range}/{s}"),
                None => range,
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|v| v.join(","))
}

pub fn parse_tz(tz: &str) -> Result<Tz, String> {
    tz.parse::<Tz>().map_err(|_| format!("fuso horário inválido: {tz}"))
}

/// Próxima ocorrência estritamente após `after`, calculada no fuso da assinatura.
pub fn next_after(expr: &str, tz: &str, after: DateTime<Utc>) -> Result<Option<DateTime<Utc>>, String> {
    let schedule = parse(expr)?;
    let tz = parse_tz(tz)?;
    Ok(schedule.after(&after.with_timezone(&tz)).next().map(|d| d.with_timezone(&Utc)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Timelike, Weekday};

    #[test]
    fn weekdays_follow_unix_semantics() {
        // Sábado 2026-12-19 12:00 UTC → próxima "dias úteis às 08:00" em São Paulo = segunda 21/12.
        let after = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap();
        let next = next_after("0 8 * * 1-5", "America/Sao_Paulo", after).unwrap().unwrap();
        let local = next.with_timezone(&chrono_tz::America::Sao_Paulo);
        assert_eq!(local.weekday(), Weekday::Mon);
        assert_eq!((local.hour(), local.minute()), (8, 0));
        assert_eq!(next.hour(), 11); // UTC-3
    }

    #[test]
    fn sunday_as_zero_and_seven() {
        let after = Utc.with_ymd_and_hms(2026, 12, 16, 0, 0, 0).unwrap(); // quarta
        for e in ["0 6 * * 0", "0 6 * * 7", "0 6 * * SUN"] {
            let n = next_after(e, "UTC", after).unwrap().unwrap();
            assert_eq!(n.weekday(), Weekday::Sun, "{e}");
        }
    }

    #[test]
    fn steps_lists_and_invalid() {
        assert!(parse("*/15 * * * *").is_ok());
        assert!(parse("0 8 1,15 * 1,3,5").is_ok());
        assert!(parse("0 8 * * *").is_ok());
        assert!(parse("0 8 * *").is_err());
        assert!(parse("0 8 * * 9").is_err());
        assert!(parse("99 8 * * *").is_err());
        assert!(parse_tz("Marte/Olympus").is_err());
    }
}
