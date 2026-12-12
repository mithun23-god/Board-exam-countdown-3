use crate::config::{Config, Subject};
use chrono::{Duration, Local, NaiveDateTime};

#[derive(Clone, PartialEq)]
pub struct RowM {
    pub name: String,
    pub date: String,
    pub days: String,
    pub state: u8, // 0 upcoming, 1 next, 2 done
}

#[derive(Clone, PartialEq)]
pub struct Model {
    pub next_lbl: String,
    pub days: String,
    pub hms: String,
    pub rows: Vec<RowM>,
}

pub fn parse_t(s: &Subject) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(&format!("{} {}", s.date.trim(), s.time.trim()), "%Y-%m-%d %H:%M").ok()
}

pub fn compute(cfg: &Config) -> Model {
    let now = Local::now().naive_local();
    let dur = Duration::milliseconds((cfg.exam_hours * 3_600_000.0) as i64);

    let mut items: Vec<(NaiveDateTime, String)> = cfg
        .subjects
        .iter()
        .filter_map(|s| parse_t(s).map(|t| (t, s.name.to_uppercase())))
        .collect();
    items.sort_by_key(|i| i.0);

    let next_idx = items.iter().position(|(t, _)| *t + dur > now);

    let mut rows = Vec::new();
    for (i, (t, name)) in items.iter().enumerate() {
        let span = *t - now;
        let date = t.format("%d %b").to_string().to_uppercase();
        if *t + dur <= now {
            rows.push(RowM { name: name.clone(), date, days: "DONE".to_string(), state: 2 });
        } else {
            let is_next = Some(i) == next_idx;
            let days = if span.num_seconds() <= 0 {
                "NOW".to_string()
            } else if t.date() == now.date() {
                "TODAY".to_string()
            } else {
                format!("{}D", span.num_seconds() / 86400)
            };
            rows.push(RowM { name: name.clone(), date, days, state: if is_next { 1 } else { 0 } });
        }
    }

    let secs_on = cfg.show_seconds;
    let next_lbl: String;
    let days: String;
    let hms: String;
    match next_idx {
        None => {
            next_lbl = "ALL EXAMS DONE".to_string();
            days = "--".to_string();
            hms = (if secs_on { "--:--:--" } else { "--:--" }).to_string();
        }
        Some(i) => {
            let (t, name) = &items[i];
            let span = *t - now;
            let total = span.num_seconds();
            if total <= 0 {
                next_lbl = format!("IN PROGRESS  \u{b7}  {}", name);
                days = "00".to_string();
                hms = (if secs_on { "00:00:00" } else { "00:00" }).to_string();
            } else {
                next_lbl = format!("NEXT  \u{b7}  {}", name);
                days = format!("{:02}", total / 86400);
                let h = (total % 86400) / 3600;
                let m = (total % 3600) / 60;
                let s = total % 60;
                hms = if secs_on { format!("{:02}:{:02}:{:02}", h, m, s) } else { format!("{:02}:{:02}", h, m) };
            }
        }
    }
    Model { next_lbl, days, hms, rows }
}
