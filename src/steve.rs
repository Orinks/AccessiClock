//! File sets from Steve's Talking Clock 2.06, concatenation.txt.
//! IDs are case-insensitive WAV stems. No recorded voice data is bundled.
use anyhow::{Result, bail, ensure};
use chrono::{NaiveTime, Timelike};

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Method {
    Simple,
    Traditional,
    Digits,
    Full,
    Natural,
    BigBen,
    Cuckoo,
    Hourly,
    Split,
    Danish,
}

use Method::*;
impl Method {
    pub fn detect(has: impl Fn(&str) -> bool) -> Result<Self> {
        let method = if has("chime") {
            BigBen
        } else if has("cuckoo") {
            Cuckoo
        } else if has("hour01") {
            Hourly
        } else if !has("its") {
            bail!("Unsupported voice folder. Expected Steve's Clock WAV files or clock.json")
        } else if has("and") {
            Danish
        } else if has("tya") || has("teena") {
            Split
        } else if has("1a") {
            Natural
        } else if has("ty") {
            Traditional
        } else if has("21") || has("59") {
            Full
        } else if has("10") || has("20") {
            Simple
        } else {
            Digits
        };
        // Check 12-hour vocabulary. Resolve optional 24-hour words on demand.
        let mut required = std::collections::BTreeSet::new();
        match method {
            BigBen => required.extend(["00", "15", "30", "45", "chime"].map(String::from)),
            Cuckoo => {
                required.insert("cuckoo".into());
            }
            Hourly => required.extend((1..=12).map(|h| format!("hour{h:02}"))),
            _ => {
                required.extend(["its", "o", "am", "pm"].map(String::from));
                for n in 1..60 {
                    required.extend(method.number(n, true))
                }
                for n in 1..=12 {
                    required.extend(method.number(n, false))
                }
            }
        }
        for id in required {
            ensure!(has(&id), "{method:?} is missing {id}.wav")
        }
        Ok(method)
    }
    fn number(self, n: u32, minute: bool) -> Vec<String> {
        let units = n % 10;
        let tens = n / 10;
        match self {
            Digits => n.to_string().chars().map(|c| c.to_string()).collect(),
            Simple | Danish if n > 20 && units != 0 => {
                let ten = (tens * 10).to_string();
                if self == Danish {
                    vec![units.to_string(), "and".into(), ten]
                } else {
                    vec![ten, units.to_string()]
                }
            }
            Traditional | Natural | Split => {
                let suffix = if minute && self == Split { "a" } else { "" };
                if n <= 12 {
                    let a = if minute && n > 0 && self != Traditional {
                        "a"
                    } else {
                        ""
                    };
                    return vec![format!("{n}{a}")];
                }
                let stem = [
                    "", "", "twen", "thir", "for", "fif", "six", "seven", "eight", "nine",
                ];
                if n < 20 {
                    vec![stem[units as usize].into(), format!("teen{suffix}")]
                } else {
                    let end = if units == 0 {
                        String::new()
                    } else {
                        units.to_string()
                    };
                    vec![stem[tens as usize].into(), format!("ty{end}{suffix}")]
                }
            }
            _ => vec![n.to_string()],
        }
    }
    pub fn ids(
        self,
        time: NaiveTime,
        h24: bool,
        scheduled: bool,
        has: impl Fn(&str) -> bool,
    ) -> Result<Vec<String>> {
        let (pm, h) = time.hour12();
        let m = time.minute();
        let mut ids = Vec::new();
        match self {
            Hourly => {
                ensure!(m == 0, "Hourly voices only play on the hour");
                ids.push(format!("hour{h:02}"))
            }
            BigBen => {
                ensure!(m.is_multiple_of(15), "Big Ben requires a quarter hour");
                ids.push(format!("{m:02}"));
                if m == 0 {
                    ids.extend(std::iter::repeat_n("chime".into(), h as usize))
                }
            }
            Cuckoo => {
                ensure!(m == 0, "Cuckoo counts whole hours only");
                ids.resize(h as usize, "cuckoo".into())
            }
            _ => {
                if scheduled && m == 0 && has("hour1") {
                    ids.push("hour1".into())
                }
                if scheduled && matches!(m, 15 | 30 | 45) && has("announcement") {
                    ids.push("announcement".into())
                }
                ids.push("its".into());
                ids.extend(self.number(if h24 { time.hour() } else { h }, false));
                if has("h") {
                    ids.push("h".into())
                }
                if m == 0 {
                    if has("00") {
                        ids.push("00".into())
                    }
                } else {
                    if m < 10 {
                        ids.push("o".into())
                    }
                    ids.extend(self.number(m, true));
                    if has("m") {
                        ids.push("m".into())
                    }
                }
                if !h24 {
                    ids.push(if pm { "pm" } else { "am" }.into())
                }
                if scheduled && m == 0 && has("hour2") {
                    ids.push("hour2".into())
                }
            }
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sequence(method: Method, h: u32, m: u32, h24: bool) -> String {
        method
            .ids(
                NaiveTime::from_hms_opt(h, m, 0).unwrap(),
                h24,
                false,
                |id| id == "00",
            )
            .unwrap()
            .join(" ")
    }
    #[test]
    fn verified_file_sets() {
        assert_eq!(sequence(Simple, 0, 5, false), "its 12 o 5 am");
        assert_eq!(sequence(Simple, 23, 43, true), "its 20 3 40 3");
        assert_eq!(sequence(Traditional, 12, 13, false), "its 12 thir teen pm");
        assert_eq!(sequence(Digits, 11, 59, false), "its 1 1 5 9 am");
        assert_eq!(sequence(Full, 12, 0, false), "its 12 00 pm");
        assert_eq!(sequence(Full, 14, 45, false), "its 2 45 pm");
        assert_eq!(sequence(Natural, 1, 11, false), "its 1 11a am");
        assert_eq!(sequence(Natural, 1, 22, false), "its 1 twen ty2 am");
        assert_eq!(sequence(BigBen, 14, 0, true), "00 chime chime");
        assert_eq!(sequence(BigBen, 14, 45, false), "45");
        assert_eq!(sequence(Cuckoo, 15, 0, false), "cuckoo cuckoo cuckoo");
        assert_eq!(sequence(Hourly, 0, 0, false), "hour12");
        assert_eq!(sequence(Split, 23, 45, true), "its twen ty3 for ty5a");
        assert_eq!(sequence(Split, 11, 19, false), "its 11 nine teena am");
        assert_eq!(sequence(Danish, 21, 31, true), "its 1 and 20 1 and 30");
    }
    #[test]
    fn optional_and_invalid() {
        let time = NaiveTime::from_hms_opt(9, 15, 0).unwrap();
        assert_eq!(
            Simple.ids(time, false, true, |_| true).unwrap(),
            ["announcement", "its", "9", "h", "15", "m", "am"]
        );
        assert!(Hourly.ids(time, false, false, |_| true).is_err());
        assert!(Method::detect(|_| false).is_err());
        assert!(
            Method::detect(|id| id == "hour01")
                .unwrap_err()
                .to_string()
                .contains("hour02")
        );
    }
    #[test]
    fn every_time_uses_only_documented_files() {
        use std::collections::BTreeSet;
        // Inventories taken independently from the 2.06 file lists.
        for method in [Simple, Traditional, Digits, Full, Natural, Split, Danish] {
            let mut ids: BTreeSet<String> = ["its", "0", "o", "00", "am", "pm"]
                .map(String::from)
                .into_iter()
                .collect();
            let max = match method {
                Simple | Danish => 20,
                Full => 59,
                Digits => 9,
                _ => 12,
            };
            ids.extend((1..=max).map(|i| i.to_string()));
            if matches!(method, Simple | Danish) {
                ids.extend(["30", "40", "50"].map(String::from))
            }
            if method == Danish {
                ids.insert("and".into());
            }
            if matches!(method, Natural | Split) {
                ids.extend((1..=12).map(|i| format!("{i}a")))
            }
            if matches!(method, Traditional | Natural | Split) {
                ids.extend(
                    [
                        "thir", "for", "fif", "six", "seven", "eight", "nine", "twen", "teen", "ty",
                    ]
                    .map(String::from),
                );
                ids.extend((1..=9).map(|i| format!("ty{i}")));
            }
            if method == Split {
                ids.extend(["tya", "teena"].map(String::from));
                ids.extend((1..=9).map(|i| format!("ty{i}a")));
            }
            assert_eq!(Method::detect(|id| ids.contains(id)).unwrap(), method);
            for h in 0..24 {
                for m in 0..60 {
                    for h24 in [false, true] {
                        for id in sequence(method, h, m, h24).split_whitespace() {
                            assert!(ids.contains(id), "{method:?} {h}:{m} needs {id}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn twelve_hour_voice_without_zero_or_oclock() {
        let has = |id: &str| {
            matches!(id, "its" | "am" | "pm" | "o" | "30" | "40" | "50")
                || id.parse::<u32>().is_ok_and(|n| (1..=20).contains(&n))
        };
        let method = Method::detect(has).unwrap();
        let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
        assert_eq!(
            method.ids(midnight, false, false, has).unwrap(),
            ["its", "12", "am"]
        );
        let full = method.ids(midnight, true, false, has).unwrap();
        assert_eq!(full, ["its", "0"]);
        assert!(!has(&full[1]));
    }
}
