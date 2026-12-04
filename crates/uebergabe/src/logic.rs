//! Reine Logik des Moduls „Übergabe“: offene Protokolle und Kataloge des Servers, der Entwurf auf
//! diesem Gerät (nur Berührtes) und die Nachricht daraus.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Nachrichtenarten im Rückkanal.
pub const ART: &str = "UEBERGABE";
pub const ART_FOTO: &str = "UEBERGABE_FOTO";
/// Stelle im Textbaustein, die vor Ort auszufüllen ist.
pub const LUECKE: char = '…';

// ---------- Stand des Servers (Startdatei, stand.uebergabe.UEBERGABE) ----------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Stand {
    pub zustaende: Vec<Zustand>,
    pub kategorien: Vec<Kategorie>,
    pub verantwortung: Vec<Verantwortung>,
    pub texte: Vec<Baustein>,
    pub protokolle: Vec<Protokoll>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Zustand {
    pub code: String,
    pub name: String,
    pub mangel: bool,
    /// Knopf „Rest …“ setzt diesen Zustand
    pub rest: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Kategorie {
    pub code: String,
    pub name: String,
    pub bauteile: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Verantwortung {
    pub code: String,
    pub name: String,
    pub tage: Option<f64>,
}

/// Textbaustein: auf dem Server gepflegt, hier Vorschlag – geändert wird nur der Mangel.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Baustein {
    pub code: String,
    pub name: String,
    pub kategorie: String,
    pub text: String,
    pub verantwortung: String,
    pub tage: Option<f64>,
    /// nur für diese Protokollarten; leer = alle
    pub arten: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Protokoll {
    pub id: String,
    pub art: String,
    pub art_name: String,
    pub titel: String,
    pub datum: String,
    pub mieter: String,
    pub bemerkungen: String,
    /// zuletzt übernommene Fassung aus der App
    pub uebernommen: String,
    pub foto_nr: i64,
    /// der Server kann Fotos ablegen
    pub foto: bool,
    /// für den Ausdruck: Mietobjekt, Vertrag …; Ort, Einleitung, Schluss
    pub kopf: Vec<(String, String)>,
    pub ort: String,
    pub einleitung: String,
    pub schluss: String,
    pub zeilen: Vec<Zeile>,
    pub zaehler: Vec<Zaehler>,
    pub pruefpunkte: Vec<Pruefpunkt>,
    pub teilnehmer: Vec<Teilnehmer>,
    pub maengel: Vec<Mangel>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zeile {
    pub zeile: i64,
    pub raum: String,
    pub bauteil: String,
    pub bauteilart: String,
    pub beschreibung: String,
    pub zustand: String,
    pub bemerkung: String,
    pub fotos: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zaehler {
    pub punkt: String,
    pub zaehlwerk: String,
    pub name: String,
    pub nummer: String,
    pub ort: String,
    pub einheit: String,
    pub letzter: Option<f64>,
    pub letzter_am: String,
    pub stand: Option<f64>,
    pub bemerkung: String,
    pub fotos: Vec<i64>,
    /// Eingabe, wie sie im Feld steht (nur Entwurf)
    pub eingabe: Option<String>,
}

impl Zaehler {
    pub fn key(&self) -> String {
        format!("{}|{}", self.punkt, self.zaehlwerk)
    }
    pub fn erledigt(&self) -> bool {
        self.stand.is_some() || !self.bemerkung.trim().is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pruefpunkt {
    pub code: String,
    pub name: String,
    /// CHECK, COUNT, TEXT
    pub art: String,
    pub hinweis: String,
    pub wert: String,
    pub bemerkung: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Teilnehmer {
    pub zeile: i64,
    pub name: String,
    pub rolle: String,
    pub anwesend: bool,
    pub unterschreibt: bool,
    pub hinweis: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mangel {
    pub id: String,
    /// Zeile unter Räume und Bauteile; 0 = Ort von Hand
    pub zeile: i64,
    pub raum: String,
    pub bauteil: String,
    pub kategorie: String,
    pub baustein: String,
    pub text: String,
    pub verantwortung: String,
    pub frist: String,
    /// steht nicht im Protokoll
    pub intern: String,
    pub fotos: Vec<i64>,
}

impl Mangel {
    pub fn ort(&self) -> String {
        [self.raum.trim(), self.bauteil.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
    }
    pub fn leer(&self) -> bool {
        self.text.trim().is_empty() && self.fotos.is_empty() && self.intern.trim().is_empty()
    }
}

/// Stand aus der Antwort der Hülle ({"UEBERGABE": {…}} bzw. null); None = der Server liefert keinen.
pub fn stand_lesen(json: &str) -> Option<Stand> {
    let v: Value = serde_json::from_str(json).ok()?;
    serde_json::from_value(v.get(ART)?.clone()).ok()
}

// ---------- Entwurf auf diesem Gerät ----------

/// Was hier erfasst wurde und der Server noch nicht übernommen hat: je Berührtem die ganze Zeile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entwurf {
    pub titel: String,
    pub zeilen: BTreeMap<i64, Zeile>,
    pub zaehler: BTreeMap<String, Zaehler>,
    pub pruefpunkte: BTreeMap<String, Pruefpunkt>,
    pub teilnehmer: BTreeMap<i64, Teilnehmer>,
    /// neue Mängel in der Reihenfolge ihrer Kennung (beginnt mit der Zeit)
    pub maengel: BTreeMap<String, Mangel>,
    pub weg: BTreeSet<String>,
    pub bemerkungen: Option<String>,
    pub foto_nr: i64,
    /// seit dem letzten Senden geändert
    pub geaendert: bool,
    /// zuletzt gesendete Fassung und ihre Nachricht
    pub gesendet: String,
    pub msg: String,
    /// gedruckte Fassung
    pub gedruckt: String,
}

impl Entwurf {
    pub fn leer(&self) -> bool {
        self.zeilen.is_empty()
            && self.zaehler.is_empty()
            && self.pruefpunkte.is_empty()
            && self.teilnehmer.is_empty()
            && self.maengel.is_empty()
            && self.weg.is_empty()
            && self.bemerkungen.is_none()
    }
}

/// Das Protokoll, wie es hier aussieht: Stand des Servers, darüber der Entwurf.
pub fn sicht(p: &Protokoll, e: &Entwurf) -> Protokoll {
    let mut p = p.clone();
    for z in &mut p.zeilen {
        if let Some(x) = e.zeilen.get(&z.zeile) {
            (z.zustand, z.bemerkung, z.fotos) = (x.zustand.clone(), x.bemerkung.clone(), x.fotos.clone());
        }
    }
    for z in &mut p.zaehler {
        if let Some(x) = e.zaehler.get(&z.key()) {
            (z.stand, z.bemerkung, z.fotos, z.eingabe) = (x.stand, x.bemerkung.clone(), x.fotos.clone(), x.eingabe.clone());
        }
    }
    for c in &mut p.pruefpunkte {
        if let Some(x) = e.pruefpunkte.get(&c.code) {
            (c.wert, c.bemerkung) = (x.wert.clone(), x.bemerkung.clone());
        }
    }
    for t in &mut p.teilnehmer {
        if let Some(x) = e.teilnehmer.get(&t.zeile) {
            t.anwesend = x.anwesend;
        }
    }
    p.maengel.retain(|m| !e.weg.contains(&m.id));
    for (id, x) in &e.maengel {
        match p.maengel.iter_mut().find(|m| &m.id == id) {
            Some(m) => *m = x.clone(),
            None if id.starts_with('z') => {} // im Programm gelöscht
            None => p.maengel.push(x.clone()),
        }
    }
    if let Some(b) = &e.bemerkungen {
        p.bemerkungen = b.clone();
    }
    p.foto_nr = p.foto_nr.max(e.foto_nr);
    p
}

/// Hat der Server die letzte Fassung übernommen, ist der Entwurf erledigt. true = geleert.
pub fn abgleich(e: &mut Entwurf, p: &Protokoll) -> bool {
    if e.geaendert || e.gesendet.is_empty() || e.leer() || p.uebernommen < e.gesendet {
        return false;
    }
    // ohne Beschreibung ging ein Mangel nicht mit: er bleibt hier
    let maengel: BTreeMap<_, _> = std::mem::take(&mut e.maengel).into_iter().filter(|(_, m)| m.text.trim().is_empty()).collect();
    *e = Entwurf { maengel, titel: std::mem::take(&mut e.titel), foto_nr: e.foto_nr, gesendet: std::mem::take(&mut e.gesendet), msg: std::mem::take(&mut e.msg), gedruckt: std::mem::take(&mut e.gedruckt), ..Default::default() };
    true
}

/// Nachricht mit dem ganzen Entwurf (stand = Zeitpunkt, ISO).
pub fn nachricht(id: &str, e: &Entwurf, stand: &str) -> String {
    let mut d = json!({
        "stand": stand,
        "text": format!("{} – erfasst", e.titel),
        "zeilen": e.zeilen.values().map(|z| json!({"zeile": z.zeile, "zustand": z.zustand, "bemerkung": z.bemerkung, "fotos": z.fotos})).collect::<Vec<_>>(),
        "zaehler": e.zaehler.values().map(|z| json!({"punkt": z.punkt, "zaehlwerk": z.zaehlwerk, "stand": z.stand, "bemerkung": z.bemerkung, "fotos": z.fotos})).collect::<Vec<_>>(),
        "pruefpunkte": e.pruefpunkte.values().map(|c| json!({"code": c.code, "wert": c.wert, "bemerkung": c.bemerkung})).collect::<Vec<_>>(),
        "teilnehmer": e.teilnehmer.values().map(|t| json!({"zeile": t.zeile, "anwesend": t.anwesend})).collect::<Vec<_>>(),
        "maengel": e.maengel.values().filter(|m| !m.text.trim().is_empty()).collect::<Vec<_>>(),
        "weg": e.weg,
    });
    if let Some(b) = &e.bemerkungen {
        d["bemerkungen"] = json!(b);
    }
    json!({"bezug": {"art": "PROTOKOLL", "id": id}, "daten": d}).to_string()
}

pub fn nachricht_foto(id: &str, nr: i64, ort: &str, inhalt: &str, aufgenommen: &str) -> String {
    json!({"bezug": {"art": "PROTOKOLL", "id": id}, "daten": {"text": format!("Foto {nr}: {ort}"), "nr": nr, "ort": ort, "typ": "image/jpeg", "inhalt": inhalt, "aufgenommen": aufgenommen}}).to_string()
}

// ---------- Räume, Bausteine, Fristen ----------

/// Räume in der Reihenfolge des Protokolls: Name, Bauteile, davon mit Zustand.
pub fn raeume(p: &Protokoll) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    for z in &p.zeilen {
        let fertig = usize::from(!z.zustand.is_empty());
        match out.iter_mut().find(|r| r.0 == z.raum) {
            Some(r) => {
                r.1 += 1;
                r.2 += fertig;
            }
            None => out.push((z.raum.clone(), 1, fertig)),
        }
    }
    out
}

/// Kategorien für ein Bauteil: passende zuerst.
pub fn kategorien<'a>(s: &'a Stand, bauteilart: &str) -> Vec<&'a Kategorie> {
    let passt = |k: &Kategorie| !bauteilart.is_empty() && k.bauteile.iter().any(|b| b == bauteilart);
    let (mut a, b): (Vec<_>, Vec<_>) = s.kategorien.iter().partition(|k| passt(k));
    a.extend(b);
    a
}

pub fn bausteine<'a>(s: &'a Stand, art: &str, kategorie: &str) -> Vec<&'a Baustein> {
    s.texte.iter().filter(|t| t.kategorie == kategorie && (t.arten.is_empty() || t.arten.iter().any(|a| a == art))).collect()
}

/// Frist ab dem Datum des Protokolls: Tage des Bausteins für seine Verantwortung, sonst die der
/// Verantwortung; leer = keine. Wie auf dem Server.
pub fn frist(s: &Stand, datum: &str, baustein: &str, verantwortung: &str) -> String {
    let b = s.texte.iter().find(|t| t.code == baustein && t.verantwortung == verantwortung).and_then(|t| t.tage);
    let tage = b.or_else(|| s.verantwortung.iter().find(|v| v.code == verantwortung).and_then(|v| v.tage));
    tage.map(|t| plus_tage(datum, t as i64)).unwrap_or_default()
}

/// Baustein wählen: Text, Verantwortung und Frist werden Vorschlag – ein selbst geschriebener Text bleibt.
pub fn baustein_waehlen(s: &Stand, datum: &str, m: &mut Mangel, code: &str) {
    let Some(t) = s.texte.iter().find(|t| t.code == code) else { return };
    let alt = s.texte.iter().find(|t| t.code == m.baustein).map(|t| t.text.as_str()).unwrap_or_default();
    if m.text.trim().is_empty() || m.text == alt {
        m.text = t.text.clone();
    } else {
        m.text = format!("{} {}", m.text.trim_end(), t.text);
    }
    m.baustein = t.code.clone();
    m.kategorie = t.kategorie.clone();
    if !t.verantwortung.is_empty() {
        m.verantwortung = t.verantwortung.clone();
        m.frist = frist(s, datum, code, &m.verantwortung);
    }
}

/// Was für ein vollständiges Protokoll noch fehlt.
pub fn offen(p: &Protokoll) -> Vec<String> {
    let mut out = Vec::new();
    let mut zahl = |n: usize, einer: &str, viele: &str| match n {
        0 => {}
        1 => out.push(format!("1 {einer}")),
        n => out.push(format!("{n} {viele}")),
    };
    zahl(p.zeilen.iter().filter(|z| z.zustand.is_empty()).count(), "Bauteil ohne Zustand", "Bauteile ohne Zustand");
    zahl(p.zaehler.iter().filter(|z| !z.erledigt()).count(), "Zähler ohne Stand", "Zähler ohne Stand");
    zahl(p.pruefpunkte.iter().filter(|c| c.wert.is_empty()).count(), "Prüfpunkt offen", "Prüfpunkte offen");
    zahl(p.maengel.iter().filter(|m| m.text.contains(LUECKE)).count(), "Mangel mit Lücke „…“ im Text", "Mängel mit Lücke „…“ im Text");
    zahl(p.maengel.iter().filter(|m| m.text.trim().is_empty()).count(), "Mangel ohne Beschreibung", "Mängel ohne Beschreibung");
    zahl(p.maengel.iter().filter(|m| m.verantwortung.is_empty()).count(), "Mangel ohne Verantwortung", "Mängel ohne Verantwortung");
    out
}

// ---------- Zahlen und Tage ----------

/// Zählerstand lesen: 1234,5 oder 1.234,5. Ein Punkt allein ist mehrdeutig.
pub fn zahl(text: &str) -> Result<f64, String> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let (ganz, rest) = match t.split_once(',') {
        Some((g, r)) => (g.replace('.', ""), r.to_string()),
        None if t.contains('.') => return Err("bitte mit Komma schreiben, z. B. 123,4".into()),
        None => (t.clone(), String::new()),
    };
    let ziffern = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if ganz.is_empty() || !ziffern(&ganz) || !ziffern(&rest) {
        return Err("keine Zahl".into());
    }
    format!("{ganz}.{rest}0").parse().map_err(|_| "keine Zahl".into())
}

pub fn zahl_de(v: f64) -> String {
    let s = format!("{v}").replace('.', ",");
    let (ganz, rest) = s.split_once(',').map(|(a, b)| (a, format!(",{b}"))).unwrap_or((&s, String::new()));
    let mut out = String::new();
    for (i, c) in ganz.chars().enumerate() {
        if i > 0 && (ganz.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out + &rest
}

/// JJJJ-MM-TT → TT.MM.JJJJ
pub fn datum_de(s: &str) -> String {
    match (s.get(8..10), s.get(5..7), s.get(0..4)) {
        (Some(t), Some(m), Some(j)) => format!("{t}.{m}.{j}"),
        _ => s.to_string(),
    }
}

/// Tag plus n Tage; "" bei ungültigem Datum.
pub fn plus_tage(s: &str, n: i64) -> String {
    let teil = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(j), Some(m), Some(t)) = (teil(0, 4), teil(5, 7), teil(8, 10)) else { return String::new() };
    // Tage seit 0000-03-01 und zurück (gregorianisch)
    let (y, mm) = if m <= 2 { (j - 1, m + 9) } else { (j, m - 3) };
    let z = 365 * y + y / 4 - y / 100 + y / 400 + (153 * mm + 2) / 5 + t - 1 + n;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    format!("{jahr:04}-{monat:02}-{tag:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand() -> Stand {
        stand_lesen(
            r#"{"UEBERGABE":{
            "zustaende":[{"code":"OK","name":"in Ordnung","mangel":false,"rest":true},{"code":"DEFECT","name":"defekt","mangel":true,"rest":false}],
            "kategorien":[{"code":"WAND","name":"Wände","bauteile":["WAND","DECKE"]},{"code":"TUER","name":"Türen","bauteile":["TUER"]},{"code":"SONST","name":"Sonstiges"}],
            "verantwortung":[{"code":"TENANT","name":"Mieter","tage":14},{"code":"LANDLORD","name":"Vermieter","tage":30},{"code":"NONE","name":"nur festgehalten"}],
            "texte":[{"code":"LOCH","name":"Dübellöcher","kategorie":"WAND","text":"… Dübellöcher nicht verschlossen.","verantwortung":"TENANT"},
                     {"code":"KABEL","name":"Kabel","kategorie":"WAND","text":"Offene Leitung.","verantwortung":"LANDLORD","tage":3,"arten":["MOVE_IN"]}],
            "protokolle":[{"id":"UA-2027-0001","art":"MOVE_OUT","art_name":"Auszug","titel":"Auszug Pohl","datum":"2027-01-29","foto":true,"foto_nr":2,
              "zeilen":[{"zeile":1,"raum":"Flur","bauteil":"Wände","bauteilart":"WAND"},{"zeile":2,"raum":"Flur","bauteil":"Türen","bauteilart":"TUER","zustand":"OK"},{"zeile":3,"raum":"Bad","bauteil":"Wände"}],
              "zaehler":[{"punkt":"MP1","zaehlwerk":"1","name":"Kaltwasser","letzter":12.5,"letzter_am":"2025-12-31"}],
              "pruefpunkte":[{"code":"KEY","name":"Schlüssel","art":"COUNT"}],"teilnehmer":[{"zeile":1,"name":"Pohl","rolle":"Mieter","anwesend":true}],
              "maengel":[{"id":"z1","zeile":2,"raum":"Flur","bauteil":"Türen","text":"klemmt","fotos":[1,2]},{"id":"g1-a","raum":"Keller","text":"Regal"}]}]}}"#,
        )
        .unwrap()
    }

    #[test]
    fn entwurf_ueber_dem_stand() {
        let s = stand();
        let p = &s.protokolle[0];
        let mut e = Entwurf { titel: "Auszug Pohl".into(), ..Default::default() };
        let mut z = p.zeilen[0].clone();
        z.zustand = "DEFECT".into();
        e.zeilen.insert(1, z);
        e.zaehler.insert("MP1|1".into(), Zaehler { stand: Some(20.0), ..p.zaehler[0].clone() });
        e.weg.insert("z1".into());
        e.maengel.insert("g2".into(), Mangel { id: "g2".into(), raum: "Flur".into(), text: "neu".into(), ..Default::default() });
        e.maengel.insert("g3".into(), Mangel { id: "g3".into(), raum: "Flur".into(), fotos: vec![3], ..Default::default() });
        e.maengel.insert("z9".into(), Mangel { id: "z9".into(), text: "im Programm gelöscht".into(), ..Default::default() });
        e.foto_nr = 3;
        e.geaendert = true;
        let v = sicht(p, &e);
        assert_eq!((v.zeilen[0].zustand.as_str(), v.zeilen[1].zustand.as_str(), v.zaehler[0].stand, v.foto_nr), ("DEFECT", "OK", Some(20.0), 3));
        assert_eq!(v.maengel.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["g1-a", "g2", "g3"]);
        assert_eq!(raeume(&v), vec![("Flur".into(), 2, 2), ("Bad".into(), 1, 0)]);

        let n: Value = serde_json::from_str(&nachricht("UA-2027-0001", &e, "2027-01-29T10:00:00.000Z")).unwrap();
        assert_eq!(n["bezug"]["id"], "UA-2027-0001");
        let d = &n["daten"];
        assert_eq!((d["zeilen"].as_array().unwrap().len(), d["zaehler"][0]["stand"].as_f64(), d["weg"][0].as_str()), (1, Some(20.0), Some("z1")));
        // ohne Beschreibung geht ein Mangel noch nicht mit
        assert_eq!(d["maengel"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect::<Vec<_>>(), ["g2", "z9"]);
        assert!(d.get("bemerkungen").is_none());

        // übernommen: erst wenn der Server diese Fassung meldet und seither nichts geändert ist
        let mut q = p.clone();
        e.gesendet = "2027-01-29T10:00:00.000Z".into();
        assert!(!abgleich(&mut e, &q));
        q.uebernommen = e.gesendet.clone();
        assert!(!abgleich(&mut e, &q));
        e.geaendert = false;
        q.uebernommen = "2027-01-29T09:00:00.000Z".into();
        assert!(!abgleich(&mut e, &q));
        q.uebernommen = e.gesendet.clone();
        assert!(abgleich(&mut e, &q) && e.maengel.keys().eq(["g3"]) && e.zeilen.is_empty() && e.foto_nr == 3 && e.titel == "Auszug Pohl");
    }

    #[test]
    fn bausteine_und_fristen() {
        let s = stand();
        assert_eq!(kategorien(&s, "TUER")[0].code, "TUER");
        assert_eq!(kategorien(&s, "").iter().map(|k| k.code.as_str()).collect::<Vec<_>>(), ["WAND", "TUER", "SONST"]);
        assert_eq!(bausteine(&s, "MOVE_OUT", "WAND").len(), 1);
        assert_eq!(bausteine(&s, "MOVE_IN", "WAND").len(), 2);
        let mut m = Mangel::default();
        baustein_waehlen(&s, "2027-01-29", &mut m, "LOCH");
        assert_eq!((m.text.as_str(), m.verantwortung.as_str(), m.frist.as_str(), m.kategorie.as_str()), ("… Dübellöcher nicht verschlossen.", "TENANT", "2027-02-12", "WAND"));
        // unveränderter Text weicht dem neuen Baustein, eigener bleibt und wird ergänzt
        baustein_waehlen(&s, "2027-01-29", &mut m, "KABEL");
        assert_eq!((m.text.as_str(), m.frist.as_str()), ("Offene Leitung.", "2027-02-01"));
        m.text = "Lampe fehlt.".into();
        baustein_waehlen(&s, "2027-01-29", &mut m, "LOCH");
        assert_eq!(m.text, "Lampe fehlt. … Dübellöcher nicht verschlossen.");
        // Tage des Bausteins nur für seine Verantwortung
        assert_eq!(frist(&s, "2027-01-29", "KABEL", "TENANT"), "2027-02-12");
        assert_eq!(frist(&s, "2027-01-29", "KABEL", "NONE"), "");
    }

    #[test]
    fn was_fehlt() {
        let s = stand();
        assert_eq!(offen(&s.protokolle[0]), ["2 Bauteile ohne Zustand", "1 Zähler ohne Stand", "1 Prüfpunkt offen", "2 Mängel ohne Verantwortung"]);
    }

    #[test]
    fn zahlen_und_tage() {
        assert_eq!(zahl("1.234,5"), Ok(1234.5));
        assert_eq!(zahl(" 77 "), Ok(77.0));
        assert!(zahl("12.5").is_err() && zahl("abc").is_err() && zahl("-3").is_err() && zahl("").is_err());
        assert_eq!((zahl_de(1234567.25), zahl_de(12.0)), ("1.234.567,25".into(), "12".into()));
        assert_eq!(plus_tage("2027-12-31", 1), "2028-01-01");
        assert_eq!(plus_tage("2028-02-28", 1), "2028-02-29");
        assert_eq!(plus_tage("2027-02-28", 1), "2027-03-01");
        assert_eq!(plus_tage("", 1), "");
    }
}
