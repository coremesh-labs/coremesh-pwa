//! Reine Logik des Moduls „Melden“ (ohne Browser): Meldungen, Schritte, Nachrichten, Zustand.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const ART: &str = "MELDUNG";
pub const TEXT: &str = "TEXT";
pub const DATEI: &str = "DATEI";
pub const ENTFERNEN: &str = "ENTFERNEN";
/// „Hat sich erledigt“: der Meldende schließt das Anliegen selbst ab.
pub const ERLEDIGT: &str = "ERLEDIGT";

/// Eine Meldung auf diesem Gerät: Kennung (GUID) und die gesendeten Schritte.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Meldung {
    pub guid: String,
    pub betreff: String,
    pub erstellt: String,
    #[serde(default)]
    pub schritte: Vec<Schritt>,
    /// auf diesem Gerät ins Archiv gelegt
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archiviert: bool,
    /// stand schon einmal im Stand des Servers – fehlt sie dort später, ist sie abgelaufen
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bekannt: bool,
}

/// Stand des Servers zu den Meldungen des Teilnehmers (Startdatei, stand.melden.MELDUNG). Die Liste
/// ist vollständig: Was fehlt, ist länger als archiv_tage abgeschlossen.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Stand {
    #[serde(default)]
    pub archiv_tage: i64,
    #[serde(default)]
    pub meldungen: Vec<StandMeldung>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StandMeldung {
    pub id: String,
    #[serde(default)]
    pub betreff: String,
    #[serde(default)]
    pub erstellt: String,
    /// NEU | VORGANG | ERLEDIGT | VERWORFEN
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub am: String,
    /// Antwort der Verwaltung
    #[serde(default)]
    pub text: String,
    /// Vorgang, wenn der Teilnehmer ihn im Modul „Vorgänge“ sieht
    #[serde(default)]
    pub vorgang: String,
    /// selbst als erledigt gemeldet
    #[serde(default)]
    pub selbst: bool,
}

impl StandMeldung {
    pub fn abgeschlossen(&self) -> bool {
        self.status == "ERLEDIGT" || self.status == "VERWORFEN"
    }
}

/// Stand aus der Antwort der Hülle ({"MELDUNG": {…}} bzw. null); None = Server liefert keinen.
pub fn stand_lesen(json: &str) -> Option<Stand> {
    let v: Value = serde_json::from_str(json).ok()?;
    serde_json::from_value(v.get(ART)?.clone()).ok()
}

pub fn im_stand<'a>(stand: Option<&'a Stand>, guid: &str) -> Option<&'a StandMeldung> {
    stand?.meldungen.iter().find(|s| s.id == guid)
}

/// Liste des Geräts mit dem Stand abgleichen: Abgelaufenes weg, auf anderem Gerät Gemeldetes dazu.
/// true = geändert (speichern). Ohne Stand bleibt alles, ebenso was noch nicht gesendet ist.
pub fn abgleichen(liste: &mut Vec<Meldung>, stand: Option<&Stand>, ausgang: &[Ausgang], heute: &str) -> bool {
    let Some(st) = stand else { return false };
    let mut neu = false;
    let vorher = liste.len();
    liste.retain_mut(|m| {
        if im_stand(stand, &m.guid).is_some() {
            neu |= !m.bekannt;
            m.bekannt = true;
            return true;
        }
        gesamt(m, ausgang) != "gesendet" || (!m.bekannt && tage(&m.erstellt, heute) <= st.archiv_tage.max(1))
    });
    neu |= liste.len() != vorher;
    for s in &st.meldungen {
        if !liste.iter().any(|m| m.guid == s.id) {
            liste.push(Meldung {
                guid: s.id.clone(),
                betreff: s.betreff.clone(),
                erstellt: s.erstellt.get(..10).unwrap_or_default().to_string(), // Server: UTC, daher nur der Tag
                bekannt: true,
                ..Default::default()
            });
            neu = true;
        }
    }
    if neu {
        liste.sort_by(|a, b| b.erstellt.cmp(&a.erstellt));
    }
    neu
}

/// Gehört die Meldung ins Archiv? Selbst abgelegt, abgeschlossen oder im Modul „Vorgänge“ zu sehen.
pub fn im_archiv(m: &Meldung, stand: Option<&Stand>, ausgang: &[Ausgang]) -> bool {
    if m.archiviert {
        return true;
    }
    if gesamt(m, ausgang) != "gesendet" {
        return false;
    }
    im_stand(stand, &m.guid).is_some_and(|s| s.abgeschlossen() || !s.vorgang.is_empty())
}

/// Lage in Worten; ohne Stand des Servers "" (wie bisher nur der Ausgang).
pub fn lage(stand: Option<&Stand>, guid: &str) -> &'static str {
    if stand.is_none() {
        return "";
    }
    let st = im_stand(stand, guid);
    if st.is_some_and(|s| s.status == "VORGANG" && !s.vorgang.is_empty()) {
        return "weiter unter „Vorgänge“";
    }
    match st.map(|s| s.status.as_str()) {
        Some("NEU") => "eingegangen",
        Some("VORGANG") => "in Bearbeitung",
        Some("ERLEDIGT") => "erledigt",
        Some("VERWORFEN") => "nicht weiter verfolgt",
        _ => "gesendet",
    }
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

/// Ein Schritt = eine Nachricht an den Server (eigene Datei unter r/).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Schritt {
    /// Nachrichten-ID (vom Ausgang der Hülle)
    pub msg: String,
    pub art: String,
    pub zeit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub typ: String,
    #[serde(default)]
    pub groesse: u64,
    /// kleines Vorschaubild (data:-URL), nur bei Bildern
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vorschau: String,
    /// bei ENTFERNEN: Nachrichten-ID der Datei
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ziel: String,
}

/// Eine ausgewählte, noch nicht gesendete Datei (vom Browser gelesen und ggf. verkleinert).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Datei {
    pub name: String,
    pub typ: String,
    /// Base64
    pub inhalt: String,
    pub groesse: u64,
    #[serde(default)]
    pub vorschau: String,
}

/// Eingabe für host.send: Bezug = Meldung mit Kennung, Daten = der Schritt.
pub fn nachricht(guid: &str, daten: Value) -> String {
    json!({"bezug": {"art": ART, "id": guid}, "daten": daten}).to_string()
}

pub fn text_daten(betreff: &str, text: &str) -> Value {
    let mut d = json!({"schritt": TEXT, "text": text.trim()});
    if !betreff.trim().is_empty() {
        d["betreff"] = json!(betreff.trim());
    }
    d
}

pub fn datei_daten(betreff: &str, f: &Datei) -> Value {
    let mut d = json!({"schritt": DATEI, "datei": {"name": f.name, "typ": f.typ, "inhalt": f.inhalt}});
    if !betreff.trim().is_empty() {
        d["betreff"] = json!(betreff.trim());
    }
    d
}

pub fn entfernen_daten(ziel: &str, grund: &str) -> Value {
    json!({"schritt": ENTFERNEN, "ziel": ziel, "text": grund.trim()})
}

pub fn erledigt_daten(text: &str) -> Value {
    json!({"schritt": ERLEDIGT, "text": text.trim()})
}

/// Ist die Datei (Nachrichten-ID) schon entfernt worden?
pub fn entfernt(m: &Meldung, msg: &str) -> bool {
    m.schritte.iter().any(|s| s.art == ENTFERNEN && s.ziel == msg)
}

/// Name der Datei zu einer Nachrichten-ID.
pub fn datei_name<'a>(m: &'a Meldung, msg: &str) -> &'a str {
    m.schritte.iter().find(|s| s.msg == msg).map(|s| s.name.as_str()).unwrap_or("")
}

/// Zustand im Ausgang je Nachricht: wartet | gesendet | abgewiesen (fehlt = gesendet und aufgeräumt).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Ausgang {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub fehler: String,
}

pub fn zustand<'a>(ausgang: &'a [Ausgang], msg: &str) -> (&'a str, &'a str) {
    ausgang
        .iter()
        .find(|a| a.id == msg)
        .map(|a| (a.status.as_str(), a.fehler.as_str()))
        .unwrap_or(("gesendet", ""))
}

/// Zusammenfassung einer Meldung für die Liste.
pub fn gesamt(m: &Meldung, ausgang: &[Ausgang]) -> &'static str {
    let st: Vec<&str> = m.schritte.iter().map(|s| zustand(ausgang, &s.msg).0).collect();
    if st.contains(&"abgewiesen") {
        "abgewiesen"
    } else if st.contains(&"wartet") {
        "wartet"
    } else {
        "gesendet"
    }
}

pub fn groesse_text(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)).replace('.', ",")
    } else {
        format!("{} KB", n.div_ceil(1024))
    }
}

/// „2026-11-08T10:15“ → „08.11.2026 10:15“
pub fn zeit_de(z: &str) -> String {
    if z.len() < 10 {
        return z.to_string();
    }
    let mut s = format!("{}.{}.{}", &z[8..10], &z[5..7], &z[0..4]);
    if z.len() >= 16 {
        s.push(' ');
        s.push_str(&z[11..16]);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nachrichten() {
        let n: Value = serde_json::from_str(&nachricht("g1", text_daten("Fleck", " Decke "))).unwrap();
        assert_eq!(n["bezug"]["art"], ART);
        assert_eq!(n["bezug"]["id"], "g1");
        assert_eq!(n["daten"]["schritt"], TEXT);
        assert_eq!(n["daten"]["text"], "Decke");
        assert_eq!(n["daten"]["betreff"], "Fleck");
        assert!(text_daten("", "x").get("betreff").is_none());
        let f = Datei { name: "a.jpg".into(), typ: "image/jpeg".into(), inhalt: "QQ==".into(), groesse: 1, vorschau: String::new() };
        assert_eq!(datei_daten("", &f)["datei"]["inhalt"], "QQ==");
        assert_eq!(entfernen_daten("m2", "falsch")["ziel"], "m2");
    }

    #[test]
    fn zustaende() {
        let m = Meldung {
            guid: "g".into(),
            schritte: vec![
                Schritt { msg: "a".into(), art: TEXT.into(), ..Default::default() },
                Schritt { msg: "b".into(), art: DATEI.into(), name: "x.pdf".into(), ..Default::default() },
                Schritt { msg: "c".into(), art: ENTFERNEN.into(), ziel: "b".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        assert!(entfernt(&m, "b") && !entfernt(&m, "a"));
        assert_eq!(datei_name(&m, "b"), "x.pdf");
        let aus = vec![Ausgang { id: "b".into(), status: "wartet".into(), fehler: String::new() }];
        assert_eq!(gesamt(&m, &aus), "wartet");
        assert_eq!(gesamt(&m, &[]), "gesendet");
        assert_eq!(zustand(&aus, "a").0, "gesendet");
    }

    #[test]
    fn stand_und_archiv() {
        let st = stand_lesen(
            r#"{"MELDUNG": {"archiv_tage": 30, "meldungen": [
                {"id": "neu", "betreff": "A", "erstellt": "2026-11-20T08:00:00Z", "status": "NEU"},
                {"id": "fertig", "betreff": "B", "erstellt": "2026-11-10T08:00:00Z", "status": "ERLEDIGT", "am": "2026-11-30", "text": "Danke"},
                {"id": "vg", "betreff": "C", "erstellt": "2026-11-11T08:00:00Z", "status": "VORGANG", "vorgang": "SM-2026-0001"},
                {"id": "vg2", "betreff": "D", "erstellt": "2026-11-12T08:00:00Z", "status": "VORGANG"}]}}"#,
        );
        let s = st.as_ref();
        let m = |g: &str, am: &str| Meldung {
            guid: g.into(),
            erstellt: am.into(),
            schritte: vec![Schritt { msg: format!("m-{g}"), art: TEXT.into(), ..Default::default() }],
            ..Default::default()
        };
        let mut liste = vec![m("neu", "2026-11-20T09:00"), m("eben", "2026-12-01T09:00"), m("offline", "2026-09-01T09:00"), m("alt", "2026-09-01T08:00"), m("fertig", "2026-11-10T09:00")];
        liste.push(Meldung { bekannt: true, ..m("abgelaufen", "2026-11-25T09:00") });
        let aus = vec![Ausgang { id: "m-offline".into(), status: "wartet".into(), fehler: String::new() }];
        // ohne Stand bleibt alles
        assert!(!abgleichen(&mut liste, None, &aus, "2026-12-02"));
        assert_eq!(liste.len(), 6);
        assert_eq!(lage(None, "neu"), "");
        assert!(abgleichen(&mut liste, s, &aus, "2026-12-02"));
        let ids: Vec<&str> = liste.iter().map(|x| x.guid.as_str()).collect();
        assert_eq!(ids, ["eben", "neu", "vg2", "vg", "fertig", "offline"]);
        assert!(!abgleichen(&mut liste, s, &aus, "2026-12-02"));
        let archiv: Vec<&str> = liste.iter().filter(|x| im_archiv(x, s, &aus)).map(|x| x.guid.as_str()).collect();
        assert_eq!(archiv, ["vg", "fertig"]);
        // Nachgetragenes wartet: wieder oben; selbst abgelegt: Archiv
        let wartet = vec![Ausgang { id: "m-fertig".into(), status: "wartet".into(), fehler: String::new() }];
        assert!(!im_archiv(liste.iter().find(|x| x.guid == "fertig").unwrap(), s, &wartet));
        assert!(im_archiv(&Meldung { archiviert: true, ..m("eben", "2026-12-01") }, s, &[]));
        assert_eq!(lage(s, "vg2"), "in Bearbeitung");
        assert_eq!(lage(s, "vg"), "weiter unter „Vorgänge“");
        assert_eq!(lage(s, "eben"), "gesendet");
        assert!(stand_lesen("null").is_none());
        // gespeicherte Liste der Fassung 1.0.0
        let alt: Vec<Meldung> = serde_json::from_str(r#"[{"guid":"g","betreff":"b","erstellt":"2026-11-08T10:15","schritte":[]}]"#).unwrap();
        assert!(!alt[0].archiviert && !alt[0].bekannt);
        assert_eq!(tage("2026-02-28", "2026-03-01"), 1);
        assert_eq!(tage("2026-12-31T10:00", "2027-01-30"), 30);
    }

    #[test]
    fn texte() {
        assert_eq!(groesse_text(1500), "2 KB");
        assert_eq!(groesse_text(3 * 1024 * 1024), "3,0 MB");
        assert_eq!(zeit_de("2026-11-08T10:15"), "08.11.2026 10:15");
    }
}
