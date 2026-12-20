//! The date as the chrome shows it.

/// `Wed 16 Dec` in the chrome's language.
pub(crate) fn short_date(now: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    let pick = |list: &str, i: usize| list.split(' ').nth(i).unwrap_or_default().to_string();
    let weekday = pick(
        crate::t!("date.weekdays"),
        now.weekday().num_days_from_monday() as usize,
    );
    let month = pick(crate::t!("date.months"), now.month0() as usize);
    crate::t!("date.short", weekday = weekday, day = now.day(), month = month)
}
