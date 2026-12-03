//! Reine Logik des Moduls „Ablesen“: Zählerliste des Servers, Eingaben lesen und prüfen,
//! Zustand der gesendeten Stände.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Nachrichtenart im Rückkanal.
pub const ART: &str = "ABLESUNG";
/// So lange gilt ein Zähler nach der Ablesung im Rundgang als erledigt (Tage).
pub const RUNDGANG_TAGE: i64 = 14;
/// Vorlauf für „fällig“ (Tage).
pub const FAELLIG_VORLAUF: i64 = 30;
/// Gesendetes bleibt höchstens so lange auf dem Gerät (Tage).
const BEHALTEN_TAGE: i64 = 90;

// ---------- Stand des Servers (Startdatei, stand.ablesen.ABLESUNG) ----------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Rundgang {
    #[serde(default)]
    pub arten: Vec<Art>,
    #[serde(default)]
    pub gebaeude: Vec<Gebaeude>,
}

/// Ableseart, z. B. turnusmäßig; foto = der Server kann Fotos dazu ablegen.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Art {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub foto: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Gebaeude {
    #[serde(default)]
    pub name: String,
    pub punkte: Vec<Punkt>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Punkt {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub sparte: String,
    pub geraet: String,
    #[serde(default)]
    pub nummern: String,
    #[serde(default)]
    pub ort: String,
    #[serde(default)]
    pub weg: String,
    #[serde(default)]
    pub zugang: String,
    #[serde(default)]
    pub kontakt: String,
    /// nächste Ablesung (JJJJ-MM-TT)
    #[serde(default)]
    pub faellig: String,
    /// Nachfrage ab so viel Prozent über dem üblichen Verbrauch; 0 = nie
    #[serde(default)]
    pub auffaellig: f64,
    /// Verbrauch hängt von der Jahreszeit ab (Heizung)
    #[serde(default)]
    pub saison: bool,
    pub zaehlwerke: Vec<Zaehlwerk>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Zaehlwerk {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub einheit: String,
    #[serde(default)]
    pub stellen: usize,
    #[serde(default)]
    pub ueberlauf: f64,
    /// üblicher Verbrauch je Tag; 0 = unbekannt
    #[serde(default)]
    pub je_tag: f64,
    /// letzte Stände, neueste zuerst
    #[serde(default)]
    pub staende: Vec<Stand>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Stand {
    pub am: String,
    #[serde(default)]
    pub art: String,
    pub stand: f64,
}

/// Stand aus der Antwort der Hülle ({"ABLESUNG": {…}} bzw. null); None = der Server liefert keinen.
pub fn stand_lesen(json: &str) -> Option<Rundgang> {
    let v: Value = serde_json::from_str(json).ok()?;
    serde_json::from_value(v.get(ART)?.clone()).ok()
}

pub fn punkt<'a>(r: &'a Rundgang, id: &str) -> Option<&'a Punkt> {
    r.gebaeude.iter().flat_map(|g| &g.punkte).find(|p| p.id == id)
}

// ---------- Auf diesem Gerät erfasst ----------

/// Eine gesendete Ablesung = eine Nachricht: ein Gerät, ein Tag, alle Zählwerke.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ablesung {
    /// Nachrichten-ID (vom Ausgang der Hülle)
    pub msg: String,
    pub geraet: String,
    pub datum: String,
    pub art: String,
    pub staende: Vec<(String, f64)>,
    #[serde(default)]
    pub fotos: usize,
    /// Nummer des neuen Zählers: Tausch – die Stände gehören dann zum neuen; "" = normale Ablesung
    #[serde(default)]
    pub tausch: String,
}

/// Zählertausch, vor Ort festgestellt. Kein Endstand = unbekannt, kein Anfangsstand = 0.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tausch {
    pub nummer: String,
    pub datum: String,
    pub ende: Vec<(String, f64)>,
    pub anfang: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Ausgang {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub fehler: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zustand {
    Wartet,
    Abgewiesen,
    Gesendet,
    Uebernommen,
}

pub fn zustand(a: &Ablesung, p: Option<&Punkt>, ausgang: &[Ausgang]) -> Zustand {
    match ausgang.iter().find(|x| x.id == a.msg).map(|x| x.status.as_str()) {
        Some("wartet") => return Zustand::Wartet,
        Some("abgewiesen") => return Zustand::Abgewiesen,
        _ => {}
    }
    // Tausch übernommen = der Messpunkt hat ein anderes Gerät; dann fragt niemand mehr nach diesem
    let da = a.tausch.is_empty() && p.is_some_and(|p| {
        a.staende.iter().all(|(code, wert)| {
            p.zaehlwerke
                .iter()
                .any(|z| &z.code == code && z.staende.iter().any(|s| s.am == a.datum && s.art == a.art && s.stand == *wert))
        })
    });
    if da {
        Zustand::Uebernommen
    } else {
        Zustand::Gesendet
    }
}

/// Neue Ablesung merken; eine frühere für denselben Tag und dieselbe Art ist damit überholt.
pub fn merken(liste: &mut Vec<Ablesung>, neu: Ablesung) {
    liste.retain(|a| !(a.geraet == neu.geraet && a.datum == neu.datum && a.art == neu.art && a.tausch.is_empty() == neu.tausch.is_empty()));
    liste.insert(0, neu);
}

/// Aufräumen: Übernommenes steht in der Liste des Servers, sehr Altes hilft niemandem mehr.
pub fn aufraeumen(liste: &mut Vec<Ablesung>, r: &Rundgang, ausgang: &[Ausgang], heute: &str) -> bool {
    let vorher = liste.len();
    liste.retain(|a| {
        let p = r.gebaeude.iter().flat_map(|g| &g.punkte).find(|p| p.geraet == a.geraet);
        match zustand(a, p, ausgang) {
            Zustand::Wartet => true,
            Zustand::Uebernommen => tage(&a.datum, heute) <= RUNDGANG_TAGE,
            _ => tage(&a.datum, heute) <= BEHALTEN_TAGE,
        }
    });
    liste.len() != vorher
}

/// Stände eines Zählwerks, neueste zuerst: Server und auf diesem Gerät Erfasstes zusammen.
pub fn staende(p: &Punkt, z: &Zaehlwerk, eigene: &[Ablesung], ausgang: &[Ausgang]) -> Vec<Stand> {
    let mut out = z.staende.clone();
    for a in eigene.iter().filter(|a| a.geraet == p.geraet && a.tausch.is_empty() && zustand(a, Some(p), ausgang) != Zustand::Abgewiesen) {
        if let Some((_, w)) = a.staende.iter().find(|(c, _)| c == &z.code) {
            out.retain(|s| !(s.am == a.datum && s.art == a.art));
            out.push(Stand { am: a.datum.clone(), art: a.art.clone(), stand: *w });
        }
    }
    out.sort_by(|a, b| b.am.cmp(&a.am).then(b.stand.total_cmp(&a.stand)));
    out
}

/// Letzte Ablesung des Messpunkts (Tag), "" = keine.
pub fn zuletzt(p: &Punkt, eigene: &[Ablesung], ausgang: &[Ausgang]) -> String {
    p.zaehlwerke.iter().filter_map(|z| staende(p, z, eigene, ausgang).first().map(|s| s.am.clone())).max().unwrap_or_default()
}

/// Gemeldeter Tausch, den der Server noch nicht übernommen hat.
pub fn getauscht<'a>(p: &Punkt, eigene: &'a [Ablesung], ausgang: &[Ausgang]) -> Option<&'a Ablesung> {
    eigene.iter().find(|a| a.geraet == p.geraet && !a.tausch.is_empty() && zustand(a, Some(p), ausgang) != Zustand::Abgewiesen)
}

/// In diesem Rundgang schon abgelesen?
pub fn erledigt(p: &Punkt, eigene: &[Ablesung], ausgang: &[Ausgang], heute: &str) -> bool {
    if getauscht(p, eigene, ausgang).is_some() {
        return true;
    }
    let l = zuletzt(p, eigene, ausgang);
    !l.is_empty() && tage(&l, heute) <= RUNDGANG_TAGE
}

pub fn faellig(p: &Punkt, heute: &str) -> bool {
    !p.faellig.is_empty() && tage(heute, &p.faellig) <= FAELLIG_VORLAUF
}

// ---------- Eingabe ----------

/// Zahl, wie man sie tippt: „12345,6“, „12.345,6“, „12345.6“. Ein Punkt vor genau drei Ziffern
/// trennt Tausender – außer das Zählwerk hat drei Nachkommastellen, dann ist es nicht eindeutig.
pub fn zahl(text: &str, stellen: usize) -> Result<f64, String> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let falsch = || format!("„{}“ ist keine Zahl", text.trim());
    let norm = if t.contains(',') {
        t.replace('.', "").replacen(',', ".", 1)
    } else if t.contains('.') {
        let teile: Vec<&str> = t.split('.').collect();
        let tausender = teile[1..].iter().all(|x| x.len() == 3) && (1..=3).contains(&teile[0].len());
        if teile.len() == 2 && tausender && stellen == 3 {
            return Err(format!("„{t}“ ist nicht eindeutig – bitte das Komma verwenden"));
        }
        if tausender {
            t.replace('.', "")
        } else if teile.len() == 2 {
            t.clone()
        } else {
            return Err(falsch());
        }
    } else {
        t.clone()
    };
    if norm.is_empty() || !norm.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(falsch());
    }
    norm.parse().map_err(|_| falsch())
}

/// 12345.6 mit 1 Stelle → „12.345,6“
pub fn zahl_de(v: f64, stellen: usize) -> String {
    let s = format!("{v:.stellen$}");
    let (ganz, rest) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    for (i, c) in ganz.chars().enumerate() {
        if i > 0 && (ganz.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out.push(',');
        out.push_str(rest);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Befund {
    /// geht nicht – der Server würde es abweisen
    Fehler(String),
    /// ungewöhnlich – nachsehen und bestätigen
    Frage(String),
}

/// Stand gegen die bekannten Stände prüfen (neueste zuerst).
pub fn pruefen(p: &Punkt, z: &Zaehlwerk, bekannt: &[Stand], datum: &str, art: &str, wert: f64) -> Vec<Befund> {
    let mut out = Vec::new();
    let fmt = |v: f64| format!("{} {}", zahl_de(v, z.stellen), z.einheit).trim().to_string();
    if z.ueberlauf > 0.0 && wert >= z.ueberlauf {
        return vec![Befund::Fehler(format!("{}: {} kann der Zähler nicht anzeigen", z.name, fmt(wert)))];
    }
    if let Some(s) = bekannt.iter().find(|s| s.am == datum && s.art == art && s.stand != wert) {
        out.push(Befund::Frage(format!("{}: Am {} ist schon {} erfasst und wird ersetzt, falls noch nicht geprüft oder gemeldet", z.name, datum_de(datum), fmt(s.stand))));
    }
    let andere = |s: &&Stand| !(s.am == datum && s.art == art);
    if let Some(v) = bekannt.iter().filter(andere).find(|s| s.am.as_str() <= datum) {
        let n = tage(&v.am, datum);
        let mut d = wert - v.stand;
        if d < 0.0 && z.ueberlauf > 0.0 {
            d += z.ueberlauf;
            out.push(Befund::Frage(format!("{}: kleiner als {} vom {} – ist das Zählwerk über die Null gelaufen?", z.name, fmt(v.stand), datum_de(&v.am))));
        } else if d < 0.0 {
            out.push(Befund::Fehler(format!(
                "{}: kleiner als {} vom {}. Bitte noch einmal ablesen und die Zählernummer vergleichen",
                z.name,
                fmt(v.stand),
                datum_de(&v.am)
            )));
            return out;
        }
        let ueblich = z.je_tag * n as f64;
        if n > 0 && ueblich > 0.0 && p.auffaellig > 0.0 && (!p.saison || n >= 300) && d > ueblich * (1.0 + p.auffaellig / 100.0) {
            out.push(Befund::Frage(format!("{}: {} in {} Tagen, üblich wären etwa {}", z.name, fmt(d), n, fmt(ueblich))));
        }
        if n >= 30 && d == 0.0 && z.je_tag > 0.0 {
            out.push(Befund::Frage(format!("{}: unverändert seit dem {}", z.name, datum_de(&v.am))));
        }
    }
    if z.ueberlauf == 0.0 {
        if let Some(n) = bekannt.iter().rev().filter(andere).find(|s| s.am.as_str() > datum && s.stand < wert) {
            out.push(Befund::Fehler(format!("{}: größer als {} vom {}", z.name, fmt(n.stand), datum_de(&n.am))));
        }
    }
    out
}

/// Tausch prüfen; `neu` = heutige Stände des neuen Zählers, abgelesen am `datum`.
pub fn tausch_pruefen(p: &Punkt, t: &Tausch, eigene: &[Ablesung], ausgang: &[Ausgang], datum: &str, art: &str, neu: &[(String, f64)]) -> Vec<Befund> {
    let mut out = Vec::new();
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_uppercase();
    if norm(&t.nummer).is_empty() {
        out.push(Befund::Fehler("Nummer des neuen Zählers fehlt".into()));
    } else if p.nummern.split_whitespace().any(|n| norm(n) == norm(&t.nummer)) {
        out.push(Befund::Fehler(format!("{} ist die Nummer des bisherigen Zählers", t.nummer)));
    }
    if t.datum.is_empty() || t.datum.as_str() > datum {
        out.push(Befund::Fehler("Tag des Tauschs fehlt oder liegt nach der Ablesung".into()));
        return out;
    }
    let letzte = zuletzt(p, eigene, ausgang);
    if t.datum < letzte {
        out.push(Befund::Fehler(format!("Der Tausch kann nicht vor der letzten Ablesung vom {} liegen", datum_de(&letzte))));
        return out;
    }
    let wert = |l: &[(String, f64)], c: &str| l.iter().find(|x| x.0 == c).map(|x| x.1);
    for z in &p.zaehlwerke {
        match wert(&t.ende, &z.code) {
            Some(w) => out.extend(pruefen(p, z, &staende(p, z, eigene, ausgang), &t.datum, "", w)),
            None if letzte.is_empty() => {}
            None => out.push(Befund::Frage(format!("{}: ohne Endstand des alten Zählers fehlt der Verbrauch seit dem {}", z.name, datum_de(&letzte)))),
        }
        if let Some(w) = wert(neu, &z.code) {
            let start = Stand { am: t.datum.clone(), art: String::new(), stand: wert(&t.anfang, &z.code).unwrap_or(0.0) };
            out.extend(pruefen(p, z, &[start], datum, art, w));
        }
    }
    out
}

/// Ein Foto, verkleinert. Beim Verkleinern gehen die Angaben der Kamera verloren – deshalb steht
/// der Zeitpunkt der Aufnahme (laut Gerät) daneben.
#[derive(Debug, Clone, Default)]
pub struct Foto {
    pub name: String,
    /// Base64
    pub inhalt: String,
    /// JJJJ-MM-TTTHH:MM, Ortszeit
    pub aufgenommen: String,
    pub vorschau: String,
}

/// „2026-12-31T10:15“ → „31.12.2026 10:15“
pub fn zeit_de(z: &str) -> String {
    format!("{} {}", datum_de(z), z.get(11..16).unwrap_or_default()).trim().to_string()
}

/// Eingabe für host.send: Bezug = Gerät (eigene Warteschlange je Zähler), Daten = die Ablesung.
#[allow(clippy::too_many_arguments)]
pub fn nachricht(p: &Punkt, datum: &str, zeit: &str, art: &str, staende: &[(String, f64)], bemerkung: &str, fotos: &[Foto], tausch: Option<&Tausch>) -> String {
    let text: Vec<String> = staende
        .iter()
        .map(|(c, w)| match p.zaehlwerke.iter().find(|z| &z.code == c) {
            Some(z) => format!("{} {}", zahl_de(*w, z.stellen), z.einheit),
            None => format!("{w}"),
        })
        .collect();
    let liste = |l: &[(String, f64)]| l.iter().map(|(c, w)| json!({"zaehlwerk": c, "stand": w})).collect::<Vec<_>>();
    let mut n = json!({
        "bezug": {"art": "ZAEHLER", "id": p.geraet},
        "daten": {
            "text": format!("{} {}: {}", p.name, datum_de(datum), text.join(", ")),
            "datum": datum, "zeit": zeit, "art": art, "bemerkung": bemerkung.trim(),
            "staende": liste(staende),
            "fotos": fotos.iter().map(|f| json!({"name": f.name, "typ": "image/jpeg", "inhalt": f.inhalt, "aufgenommen": f.aufgenommen})).collect::<Vec<_>>(),
        }
    });
    if let Some(t) = tausch {
        n["daten"]["tausch"] = json!({"nummer": t.nummer.trim(), "datum": t.datum, "ende": liste(&t.ende), "anfang": liste(&t.anfang)});
        n["daten"]["text"] = json!(format!("{} getauscht am {}, neue Nummer {}: {}", p.name, datum_de(&t.datum), t.nummer.trim(), text.join(", ")));
    }
    n.to_string()
}

/// Tage von a bis b (JJJJ-MM-TT…); nicht lesbar = 0.
pub fn tage(a: &str, b: &str) -> i64 {
    fn nr(s: &str) -> Option<i64> {
        let (j, m, t): (i64, i64, i64) = (s.get(..4)?.parse().ok()?, s.get(5..7)?.parse().ok()?, s.get(8..10)?.parse().ok()?);
        let (j, m) = if m <= 2 { (j - 1, m + 9) } else { (j, m - 3) };
        Some(365 * j + j / 4 - j / 100 + j / 400 + (153 * m + 2) / 5 + t)
    }
    match (nr(a), nr(b)) {
        (Some(x), Some(y)) => y - x,
        _ => 0,
    }
}

/// „2026-12-31“ → „31.12.2026“
pub fn datum_de(d: &str) -> String {
    match (d.get(..4), d.get(5..7), d.get(8..10)) {
        (Some(j), Some(m), Some(t)) => format!("{t}.{m}.{j}"),
        _ => d.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rundgang() -> Rundgang {
        stand_lesen(
            r#"{"ABLESUNG": {"arten": [{"code": "PERIODIC", "name": "turnusmäßig", "foto": true}], "gebaeude": [{"name": "Auerbachs Keller", "punkte": [
                {"id": "MP0001", "name": "Hausstrom", "geraet": "ZA0001", "auffaellig": 50, "faellig": "2026-12-31", "zaehlwerke": [
                    {"code": "1", "name": "Arbeit", "einheit": "kWh", "stellen": 1, "je_tag": 1.0, "staende": [
                        {"am": "2025-12-31", "art": "PERIODIC", "stand": 1366}, {"am": "2024-12-31", "art": "PERIODIC", "stand": 1000}]}]}]}]}}"#,
        )
        .unwrap()
    }

    #[test]
    fn zahlen() {
        for (t, st, w) in [("12345,6", 1, 12345.6), ("12.345,6", 1, 12345.6), ("12345.6", 1, 12345.6), ("12.345", 1, 12345.0), (" 1 234 ", 0, 1234.0), ("1234.567", 3, 1234.567), ("0,125", 3, 0.125)] {
            assert_eq!(zahl(t, st), Ok(w), "{t}");
        }
        for (t, st) in [("", 0), ("-5", 0), ("12a", 0), ("1,2,3", 1), ("12.345", 3), ("1.2.3", 0), (".", 0), ("1e5", 0)] {
            assert!(zahl(t, st).is_err(), "{t}");
        }
        assert_eq!(zahl_de(12345.6, 1), "12.345,6");
        assert_eq!(zahl_de(999.0, 0), "999");
        assert_eq!(zahl_de(1234567.0, 0), "1.234.567");
    }

    #[test]
    fn plausibel() {
        let r = rundgang();
        let p = punkt(&r, "MP0001").unwrap();
        let z = &p.zaehlwerke[0];
        let pr = |d: &str, w: f64| pruefen(p, z, &z.staende, d, "PERIODIC", w);
        assert!(pr("2026-12-31", 1731.0).is_empty());
        assert!(matches!(&pr("2026-12-31", 1300.0)[..], [Befund::Fehler(_)]));
        assert!(matches!(&pr("2026-12-31", 2366.0)[..], [Befund::Frage(t)] if t.contains("1.000,0 kWh in 365 Tagen")));
        assert!(matches!(&pr("2026-12-31", 1366.0)[..], [Befund::Frage(t)] if t.contains("unverändert")));
        assert!(matches!(&pr("2025-12-31", 1367.0)[..], [Befund::Frage(t)] if t.contains("ersetzt")));
        assert!(matches!(&pr("2025-06-30", 1400.0)[..], [Befund::Frage(_), Befund::Fehler(_)]), "später kleiner");
        // Überlauf: kleiner ist möglich, wird aber nachgefragt
        let zu = Zaehlwerk { ueberlauf: 10000.0, ..z.clone() };
        let mut st = z.staende.clone();
        st[0].stand = 9900.0;
        assert!(matches!(&pruefen(p, &zu, &st, "2026-12-31", "PERIODIC", 200.0)[..], [Befund::Frage(_)]));
        assert!(matches!(&pruefen(p, &zu, &st, "2026-12-31", "PERIODIC", 10000.0)[..], [Befund::Fehler(_)]));
        // Heizung: ein halber Winter ist kein Vergleich
        let ps = Punkt { saison: true, ..p.clone() };
        assert!(pruefen(&ps, z, &z.staende, "2026-02-28", "PERIODIC", 2000.0).is_empty());
    }

    #[test]
    fn verlauf() {
        let mut r = rundgang();
        let a = |msg: &str, w: f64| Ablesung { msg: msg.into(), geraet: "ZA0001".into(), datum: "2026-12-31".into(), art: "PERIODIC".into(), staende: vec![("1".into(), w)], fotos: 1, tausch: String::new() };
        let mut l = vec![];
        merken(&mut l, a("m1", 1700.0));
        merken(&mut l, a("m2", 1710.0));
        assert_eq!(l.len(), 1);
        let wartet = vec![Ausgang { id: "m2".into(), status: "wartet".into(), fehler: String::new() }];
        let weg = vec![Ausgang { id: "m2".into(), status: "abgewiesen".into(), fehler: "x".into() }];
        {
            let p = punkt(&r, "MP0001").unwrap();
            assert_eq!(zustand(&l[0], Some(p), &wartet), Zustand::Wartet);
            assert_eq!(zustand(&l[0], Some(p), &[]), Zustand::Gesendet);
            assert_eq!(staende(p, &p.zaehlwerke[0], &l, &[])[0].stand, 1710.0);
            assert_eq!(staende(p, &p.zaehlwerke[0], &l, &weg)[0].stand, 1366.0);
            assert!(faellig(p, "2026-12-03") && !faellig(p, "2026-11-01"));
            assert!(!erledigt(p, &[], &[], "2027-01-02") && erledigt(p, &l, &[], "2027-01-02"));
        }
        // der Server hat ihn: übernommen, nach dem Rundgang weg vom Gerät
        r.gebaeude[0].punkte[0].zaehlwerke[0].staende.insert(0, Stand { am: "2026-12-31".into(), art: "PERIODIC".into(), stand: 1710.0 });
        assert_eq!(zustand(&l[0], punkt(&r, "MP0001"), &[]), Zustand::Uebernommen);
        assert!(!aufraeumen(&mut l, &r, &[], "2027-01-05"));
        assert!(aufraeumen(&mut l, &r, &[], "2027-01-20") && l.is_empty());
        assert!(stand_lesen("null").is_none());
    }

    #[test]
    fn senden() {
        let r = rundgang();
        let n: Value = serde_json::from_str(&nachricht(punkt(&r, "MP0001").unwrap(), "2026-12-31", "10:15", "PERIODIC", &[("1".into(), 1710.5)], " ok ", &[Foto { name: "z.jpg".into(), inhalt: "QQ==".into(), aufgenommen: "2026-12-31T10:14".into(), vorschau: "x".into() }], None)).unwrap();
        assert!(n["daten"].get("tausch").is_none());
        assert_eq!(n["bezug"]["id"], "ZA0001");
        assert_eq!(n["daten"]["text"], "Hausstrom 31.12.2026: 1.710,5 kWh");
        assert_eq!(n["daten"]["staende"][0]["stand"], 1710.5);
        assert_eq!(n["daten"]["fotos"][0]["inhalt"], "QQ==");
        assert_eq!(n["daten"]["fotos"][0]["aufgenommen"], "2026-12-31T10:14");
        assert!(n["daten"]["fotos"][0].get("vorschau").is_none());
        assert_eq!(zeit_de("2026-12-31T10:14"), "31.12.2026 10:14");
        assert_eq!(n["daten"]["bemerkung"], "ok");
    }

    #[test]
    fn zaehlertausch() {
        let mut r = rundgang();
        r.gebaeude[0].punkte[0].nummern = "Zählernummer 1FAUST0815".into();
        let p = punkt(&r, "MP0001").unwrap();
        let t = Tausch { nummer: "2MEPHISTO".into(), datum: "2026-03-01".into(), ende: vec![("1".into(), 1420.0)], anfang: vec![] };
        let pr = |t: &Tausch, w: f64| tausch_pruefen(p, t, &[], &[], "2026-03-10", "PERIODIC", &[("1".into(), w)]);
        assert!(pr(&t, 9.0).is_empty());
        let fehler = |t: Tausch, w: f64| pr(&t, w).iter().any(|b| matches!(b, Befund::Fehler(_)));
        assert!(fehler(Tausch { nummer: " ".into(), ..t.clone() }, 9.0));
        assert!(fehler(Tausch { nummer: "1faust-0815".into(), ..t.clone() }, 9.0));
        assert!(fehler(Tausch { datum: "2026-03-11".into(), ..t.clone() }, 9.0));
        assert!(fehler(Tausch { datum: "2025-06-01".into(), ..t.clone() }, 9.0));
        assert!(fehler(Tausch { ende: vec![("1".into(), 1300.0)], ..t.clone() }, 9.0));
        assert!(fehler(Tausch { anfang: vec![("1".into(), 10.0)], ..t.clone() }, 9.0));
        assert!(matches!(&pr(&Tausch { ende: vec![], ..t.clone() }, 9.0)[..], [Befund::Frage(x)] if x.contains("ohne Endstand")));
        let n: Value = serde_json::from_str(&nachricht(p, "2026-03-10", "10:15", "PERIODIC", &[("1".into(), 9.0)], "", &[], Some(&t))).unwrap();
        assert_eq!(n["bezug"]["id"], "ZA0001");
        assert_eq!(n["daten"]["tausch"]["ende"][0]["stand"], 1420.0);
        assert_eq!(n["daten"]["text"], "Hausstrom getauscht am 01.03.2026, neue Nummer 2MEPHISTO: 9,0 kWh");
        // gemeldet: erledigt, aber kein Stand des alten Zählers
        let l = vec![Ablesung { msg: "m1".into(), geraet: "ZA0001".into(), datum: "2026-03-10".into(), art: "PERIODIC".into(), staende: vec![("1".into(), 9.0)], fotos: 0, tausch: "2MEPHISTO".into() }];
        assert_eq!(zustand(&l[0], Some(p), &[]), Zustand::Gesendet);
        assert!(erledigt(p, &l, &[], "2026-03-11") && staende(p, &p.zaehlwerke[0], &l, &[])[0].stand == 1366.0);
        let weg = vec![Ausgang { id: "m1".into(), status: "abgewiesen".into(), fehler: "x".into() }];
        assert!(getauscht(p, &l, &weg).is_none());
    }
}
