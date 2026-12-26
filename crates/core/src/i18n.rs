//! English is the source language; the key is the English text itself. `{app}` in a text is the
//! name of the program, which may still change.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tongue {
    #[default]
    En,
    Pl,
    Pt,
}
use Tongue::*;

impl Tongue {
    /// From a name such as `pt-BR`.
    pub fn of(locale: &str) -> Tongue {
        match locale.get(..2).map(str::to_lowercase).as_deref() {
            Some("pl") => Pl,
            Some("pt") => Pt,
            _ => En,
        }
    }
    /// The two letters others know it by.
    pub fn code(self) -> &'static str {
        match self {
            En => "en",
            Pl => "pl",
            Pt => "pt",
        }
    }
    /// Whether decimals follow a comma.
    pub fn comma(self) -> bool {
        self != En
    }
}

static TONGUE: AtomicU8 = AtomicU8::new(0);

pub fn speak(t: Tongue) {
    TONGUE.store(t as u8, Ordering::Relaxed);
}
pub fn tongue() -> Tongue {
    match TONGUE.load(Ordering::Relaxed) {
        1 => Pl,
        2 => Pt,
        _ => En,
    }
}

type Table = HashMap<&'static str, &'static str>;

fn table(t: Tongue) -> &'static Table {
    static T: [OnceLock<Table>; 3] = [const { OnceLock::new() }; 3];
    fn named(s: &'static str) -> &'static str {
        // A handful of texts, once each.
        if s.contains("{app}") {
            Box::leak(s.replace("{app}", crate::APP).into_boxed_str())
        } else {
            s
        }
    }
    let lines = |s: &'static str| s.lines().filter_map(|l| l.split_once(" = "));
    T[t as usize].get_or_init(|| match t {
        En => lines(include_str!("pl.txt")).filter(|(k, _)| k.contains("{app}")).map(|(k, _)| (k, named(k))).collect(),
        Pl => lines(include_str!("pl.txt")).map(|(k, v)| (k, named(v))).collect(),
        Pt => lines(include_str!("pt.txt")).map(|(k, v)| (k, named(v))).collect(),
    })
}

pub fn tr(en: &'static str) -> &'static str {
    match tongue() {
        En if !en.contains("{app}") => en,
        t => table(t).get(en).copied().unwrap_or(en),
    }
}
/// Whether every language has it.
pub fn known(en: &str) -> bool {
    [Pl, Pt].iter().all(|t| table(*t).contains_key(en))
}

/// `n` of something, with the plural forms of Polish and Portuguese:
/// `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"], ["app", "apps"])`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3], pt: [&str; 2]) -> String {
    let word = match tongue() {
        Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Pt => pt[(n > 1) as usize],
        En if n == 1 => one,
        En => many,
    };
    format!("{n} {word}")
}

/// A number with one decimal or none, written the way the language does.
pub fn decimal(n: f64, places: usize) -> String {
    let s = format!("{n:.places$}");
    if tongue().comma() {
        s.replace('.', ",")
    } else {
        s
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_PT: [&str; 12] = ["Janeiro", "Fevereiro", "Março", "Abril", "Maio", "Junho", "Julho", "Agosto", "Setembro", "Outubro", "Novembro", "Dezembro"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_PT: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_PT: [&str; 7] = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];

pub fn weekday(w: usize) -> &'static str {
    match tongue() {
        En => DAYS[w % 7],
        Pl => DAYS_PL[w % 7],
        Pt => DAYS_PT[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match tongue() {
        En => &DAYS[w % 7][..3],
        Pl => SHORT_PL[w % 7],
        Pt => SHORT_PT[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match tongue() {
        En => MONTHS[i],
        Pl => MONTHS_PL_NOM[i],
        Pt => MONTHS_PT[i],
    }
}
/// Polish and Portuguese names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Dec 24, 2026` / `24 gru 2026` / `24 dez 2026`.
pub fn short_date(d: crate::date::Date) -> String {
    let m: String = month(d.m).chars().take(3).collect();
    match tongue() {
        En => format!("{m} {}, {}", d.d, d.y),
        _ => format!("{} {} {}", d.d, m.to_lowercase(), d.y),
    }
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `quinta-feira, 24 de dezembro`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match tongue() {
        En => format!("{day}, {} {}", MONTHS[i], d.d),
        Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Pt => format!("{day}, {} de {}", d.d, MONTHS_PT[i].to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// One test for all of it: the language is the same for the whole program.
    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, "file", "files", ["plik", "pliki", "plików"], ["arquivo", "arquivos"]);
        let day = crate::date::Date::new(2026, 12, 24);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        assert_eq!((tr("Update {app}"), tr("Copy")), (format!("Update {}", crate::APP).as_str(), "Copy"));
        speak(Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(day), "czwartek, 24 grudnia");
        speak(Pt);
        assert_eq!([f(0), f(1), f(2)], ["0 arquivo", "1 arquivo", "2 arquivos"].map(String::from));
        assert_eq!((long_date(day).as_str(), weekday_short(2), month(3)), ("quinta-feira, 24 de dezembro", "qua.", "Março"));
        assert_eq!((tr("Copy"), tr("Update {app}"), decimal(1.25, 1)), ("Copiar", format!("Atualizar {}", crate::APP).as_str(), "1,2".into()));
        speak(En);
        assert_eq!(long_date(day), "Thursday, December 24");
    }
    #[test]
    fn languages_by_name() {
        assert_eq!([Tongue::of("pt-BR"), Tongue::of("PT"), Tongue::of("pl-PL"), Tongue::of("de-DE"), Tongue::of("")], [Pt, Pt, Pl, En, En]);
    }
    /// The tables have the same texts, and a translation keeps the places where something is put in.
    #[test]
    fn the_tables_agree() {
        let (pl, pt) = (table(Pl), table(Pt));
        for k in pl.keys().chain(pt.keys()) {
            assert!(pl.contains_key(k) && pt.contains_key(k), "only in one language: {k}");
            assert_eq!((pl[k].matches("{}").count(), pt[k].matches("{}").count()), (k.matches("{}").count(), k.matches("{}").count()), "{k}");
        }
        assert_eq!(pt.len(), include_str!("pt.txt").lines().count(), "a text is there twice, or a line has no ` = `");
    }
}
