//! Modul „Übergabe“ (id „uebergabe“) der App CoreMesh Connect: Wohnungsübergaben und Begehungen
//! vor Ort erfassen.
//!
//! Der Server liefert die offenen Protokolle und die Kataloge (Zustände, Mängelkategorien,
//! Textbausteine, Verantwortung) über die Startdatei (host.stand); damit geht alles ohne Netz. Was
//! hier erfasst wird, steht als Entwurf auf dem Gerät und geht mit „An die Verwaltung senden“ als
//! eine Nachricht UEBERGABE hinaus – beliebig oft, die neueste Fassung gilt. Fotos gehen sofort
//! einzeln als UEBERGABE_FOTO; ohne Netz warten sie im Ausgang der Hülle.
//!
//! Textbausteine sind Vorschläge: Text, Verantwortung und Frist lassen sich je Mangel ändern.

mod druck;
mod logic;

use druck::esc;
use logic::{Entwurf, Mangel, Protokoll, Stand};
use modulhilfe::{b64, call, foto};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement};

const BILD_PX: u32 = 2000;
const BILD_Q: f64 = 0.8;
const ENTWUERFE: &str = "entwuerfe";
const BILDER: &str = "bilder";
const LUECKE_HINWEIS: &str = "„…“ bitte ersetzen, z. B. durch Anzahl oder Maß.";

/// Vorschau eines hier aufgenommenen Fotos; das Bild selbst ist beim Server bzw. im Ausgang.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Bild {
    vorschau: String,
    msg: String,
    ort: String,
}

#[derive(Clone, Default, Deserialize)]
struct Ausgang {
    id: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    fehler: String,
}

#[derive(Clone, PartialEq)]
enum Ansicht {
    Protokoll(String),
    Raum(String),
    Zaehler,
    ZaehlerNeu,
    Pruefliste,
    Maengel,
    /// Kennung des Mangels
    Mangel(String),
    Weiteres,
    Druck,
}

struct App {
    host: JsValue,
    root: HtmlElement,
    /// None = der Server liefert nichts (ältere Fassung, noch nicht veröffentlicht)
    stand: Option<Stand>,
    entwuerfe: BTreeMap<String, Entwurf>,
    bilder: BTreeMap<String, BTreeMap<i64, Bild>>,
    ausgang: Vec<Ausgang>,
    /// geöffnete Ebenen, innerste zuletzt; leer = Liste der Protokolle
    weg: Vec<Ansicht>,
    /// zuletzt geöffnetes Protokoll; bleibt in der Liste stehen, damit ein Foto, das noch
    /// gespeichert wird, seinen Platz findet
    protokoll: String,
    /// in der Auswahl der Bausteine gezeigte Kategorie
    kategorie: String,
    status: String,
    fehler: bool,
    beschaeftigt: bool,
}

type Shared = Rc<RefCell<App>>;

/// Einstieg (Modulvertrag: `mount(host, root)`).
#[wasm_bindgen(js_name = mount)]
pub async fn mount_uebergabe(host: JsValue, root: HtmlElement) -> Result<(), JsValue> {
    let app: Shared = Rc::new(RefCell::new(App {
        host,
        root,
        stand: None,
        entwuerfe: BTreeMap::new(),
        bilder: BTreeMap::new(),
        ausgang: Vec::new(),
        weg: Vec::new(),
        protokoll: String::new(),
        kategorie: String::new(),
        status: String::new(),
        fehler: false,
        beschaeftigt: false,
    }));
    install_listeners(&app)?;
    let host = app.borrow().host.clone();
    let entwuerfe = gespeichert(&host, ENTWUERFE).await;
    let bilder = gespeichert(&host, BILDER).await;
    {
        let mut a = app.borrow_mut();
        a.entwuerfe = entwuerfe;
        a.bilder = bilder;
    }
    laden(&app, false).await;
    Ok(())
}

// ---------- Laden und Speichern ----------

async fn gespeichert<T: Default + serde::de::DeserializeOwned>(host: &JsValue, key: &str) -> T {
    match call(host, "store_get", &[JsValue::from_str(key)]).await {
        Ok(v) => v.as_string().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
        Err(_) => T::default(),
    }
}

/// neu = true: vorher den Stand beim Server holen.
async fn laden(app: &Shared, neu: bool) {
    let host = app.borrow().host.clone();
    let ausgang = ausgang_laden(&host).await;
    let stand = match call(&host, "stand", &[JsValue::from_bool(neu)]).await {
        Ok(v) => v.as_string().and_then(|j| logic::stand_lesen(&j)),
        Err(_) => None,
    };
    {
        let mut a = app.borrow_mut();
        a.ausgang = ausgang;
        if stand.is_some() || !neu {
            a.stand = stand;
        }
        a.beschaeftigt = false;
        a.status.clear();
        aufraeumen(&mut a);
        paint(&mut a);
    }
    speichern(app, true).await;
}

/// Übernommenes aus dem Entwurf nehmen; Entwürfe abgeschlossener Protokolle fallen weg, wenn
/// nichts Ungesendetes darin steht.
fn aufraeumen(a: &mut App) {
    let App { stand: Some(s), entwuerfe, bilder, weg, .. } = a else { return };
    for p in &s.protokolle {
        if let Some(e) = entwuerfe.get_mut(&p.id) {
            logic::abgleich(e, p);
        }
    }
    let offen = |id: &str| s.protokolle.iter().any(|p| p.id == id);
    entwuerfe.retain(|id, e| offen(id) || e.geaendert);
    bilder.retain(|id, _| offen(id));
    if let Some(Ansicht::Protokoll(id)) = weg.first() {
        if !offen(id) {
            weg.clear();
        }
    }
}

async fn ausgang_laden(host: &JsValue) -> Vec<Ausgang> {
    match call(host, "ausgang", &[]).await {
        Ok(v) => v.as_string().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Entwürfe (und Vorschaubilder) auf dem Gerät sichern; ein Fehler steht groß da.
async fn speichern(app: &Shared, bilder: bool) -> bool {
    let (host, mut teile) = {
        let a = app.borrow();
        (a.host.clone(), vec![(ENTWUERFE, serde_json::to_string(&a.entwuerfe))])
    };
    if bilder {
        teile.push((BILDER, serde_json::to_string(&app.borrow().bilder)));
    }
    for (key, json) in teile {
        let json = json.unwrap_or_else(|_| "{}".into());
        let r = call(&host, "store_put", &[JsValue::from_str(key), JsValue::from_str(&json)]).await;
        let ok = matches!(&r, Ok(v) if v.as_bool() != Some(false));
        if !ok {
            melde(app, "Nicht auf dem Gerät gespeichert: Speicher voll oder gesperrt. Bitte jetzt an die Verwaltung senden.", true);
            return false;
        }
    }
    true
}

// ---------- Ereignisse ----------

fn install_listeners(app: &Shared) -> Result<(), JsValue> {
    let root = app.borrow().root.clone();
    let a = app.clone();
    let on_click = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
        let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).and_then(|t| t.closest("[data-act]").ok().flatten()) else { return };
        let act = el.get_attribute("data-act").unwrap_or_default();
        if act == "dateien" || (a.borrow().beschaeftigt && act != "back") {
            return;
        }
        klick(&a, &act, &|n| el.get_attribute(n).unwrap_or_default());
    });
    root.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref())?;
    on_click.forget();

    // Tippen: nur merken; Verlassen des Felds bzw. Auswahl: sichern und neu zeichnen, wo nötig
    for name in ["input", "change"] {
        let a = app.clone();
        let fertig = name == "change";
        let on = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
            let Some(t) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
            if t.get_attribute("data-act").as_deref() == Some("dateien") {
                let Some(input) = t.dyn_ref::<web_sys::HtmlInputElement>() else { return };
                let Some(list) = input.files().filter(|_| fertig) else { return };
                let files: Vec<web_sys::File> = (0..list.length()).filter_map(|i| list.get(i)).collect();
                input.set_value("");
                if !a.borrow().beschaeftigt && !files.is_empty() {
                    spawn_local(fotos(a.clone(), t.get_attribute("data-ort").unwrap_or_default(), files));
                }
                return;
            }
            let Some(feld) = t.get_attribute("data-f") else { return };
            let wert = if let Some(i) = t.dyn_ref::<web_sys::HtmlInputElement>() {
                if i.type_() == "checkbox" {
                    if i.checked() { "1".into() } else { String::new() }
                } else {
                    i.value()
                }
            } else if let Some(s) = t.dyn_ref::<web_sys::HtmlSelectElement>() {
                s.value()
            } else if let Some(x) = t.dyn_ref::<web_sys::HtmlTextAreaElement>() {
                x.value()
            } else {
                return;
            };
            {
                let mut x = a.borrow_mut();
                let key = t.get_attribute("data-k").unwrap_or_default();
                if eingabe(&mut x, &feld, &key, &wert) && fertig {
                    paint(&mut x);
                } else if fertig {
                    hinweis_setzen(&x, &feld, &key, &wert);
                }
            }
            if fertig {
                let a2 = a.clone();
                spawn_local(async move {
                    speichern(&a2, false).await;
                });
            }
        });
        root.add_event_listener_with_callback(name, on.as_ref().unchecked_ref())?;
        on.forget();
    }
    Ok(())
}

fn klick(app: &Shared, act: &str, attr: &dyn Fn(&str) -> String) {
    let mut nach_oben = false;
    {
        let mut a = app.borrow_mut();
        a.status.clear();
        match act {
            // „open“ und „back“ kennt auch die Zurück-Taste (web/nav.js der Hülle)
            "open" => {
                let id = attr("data-id");
                let ziel = match attr("data-ziel").as_str() {
                    "protokoll" => {
                        a.protokoll = id.clone();
                        Ansicht::Protokoll(id)
                    }
                    "raum" => Ansicht::Raum(id),
                    "zaehler" => Ansicht::Zaehler,
                    "zaehler-neu" => Ansicht::ZaehlerNeu,
                    "pruefliste" => Ansicht::Pruefliste,
                    "maengel" => Ansicht::Maengel,
                    "weiteres" => Ansicht::Weiteres,
                    "druck" => Ansicht::Druck,
                    "mangel" => {
                        a.kategorie.clear();
                        Ansicht::Mangel(id)
                    }
                    "neu" => Ansicht::Mangel(mangel_neu(&mut a, id.parse().unwrap_or(0))),
                    _ => return,
                };
                a.weg.push(ziel);
                nach_oben = true;
            }
            "back" => {
                if let Some(Ansicht::Mangel(id)) = a.weg.pop() {
                    verwerfen_wenn_leer(&mut a, &id);
                }
                nach_oben = true;
            }
            "zustand" => {
                let (z, wert) = (attr("data-z").parse().unwrap_or(0), attr("data-w"));
                zeile_aendern(&mut a, z, |x| x.zustand = if x.zustand == wert { String::new() } else { wert });
            }
            "rest" => {
                let Some(Ansicht::Raum(raum)) = a.weg.last().cloned() else { return };
                let wert = attr("data-w");
                let offen: Vec<i64> = aktuell(&a).map(|(_, p)| p.zeilen.iter().filter(|z| z.raum == raum && z.zustand.is_empty()).map(|z| z.zeile).collect()).unwrap_or_default();
                for z in offen {
                    zeile_aendern(&mut a, z, |x| x.zustand = wert.clone());
                }
            }
            "nummer-art" => {
                let (punkt, art) = (attr("data-k"), attr("data-w"));
                punkt_aendern(&mut a, &punkt, |z| z.nummer_art = if z.nummer_art == art { String::new() } else { art.clone() });
            }
            "zaehler-weg" => {
                let punkt = attr("data-k");
                if let Some(e) = entwurf(&mut a) {
                    e.zaehler.retain(|_, z| z.punkt != punkt);
                    e.weg_zaehler.insert(punkt);
                    e.geaendert = true;
                }
            }
            "zaehler-dazu" => {
                if let Err(f) = zaehler_dazu(&mut a) {
                    // ohne neu zu zeichnen: das Formular bleibt ausgefüllt
                    if let Some(p) = a.root.query_selector("[data-hinweis]").ok().flatten() {
                        p.set_text_content(Some(&f));
                        let _ = p.remove_attribute("hidden");
                    }
                    return;
                }
                zurueck_klicken(a);
                return;
            }
            "wert" => {
                eingabe(&mut a, "c.wert", &attr("data-k"), &attr("data-w"));
            }
            "kategorie" => a.kategorie = attr("data-w"),
            "baustein" => {
                let code = attr("data-w");
                let (stand, datum) = (a.stand.clone().unwrap_or_default(), aktuell(&a).map(|(_, p)| p.datum).unwrap_or_default());
                mangel_aendern(&mut a, |m| logic::baustein_waehlen(&stand, &datum, m, &code));
            }
            "foto-weg" => foto_loesen(&mut a, &attr("data-ort"), attr("data-nr").parse().unwrap_or(0)),
            "loeschen" => {
                let Some(Ansicht::Mangel(id)) = a.weg.last().cloned() else { return };
                if let Some(e) = entwurf(&mut a) {
                    e.maengel.remove(&id);
                    e.weg.insert(id);
                    e.geaendert = true;
                }
                zurueck_klicken(a);
                return;
            }
            "verwerfen" => {
                a.entwuerfe.remove(&attr("data-id"));
            }
            "senden" => {
                drop(a);
                spawn_local(senden(app.clone()));
                return;
            }
            "drucken" | "datei" => {
                drop(a);
                spawn_local(drucken(app.clone(), act == "datei"));
                return;
            }
            "aktualisieren" => {
                a.beschaeftigt = true;
                a.status = "Wird aktualisiert …".into();
                a.fehler = false;
                paint(&mut a);
                let a2 = app.clone();
                spawn_local(async move { laden(&a2, true).await });
                return;
            }
            _ => return,
        }
        paint(&mut a);
        if nach_oben {
            let _ = a.root.scroll_into_view_with_bool(true);
        }
    }
    let a2 = app.clone();
    spawn_local(async move {
        speichern(&a2, false).await;
    });
}

// ---------- Entwurf ändern ----------

fn aktuelle_id(a: &App) -> Option<&str> {
    Some(a.protokoll.as_str()).filter(|id| !id.is_empty())
}

/// Offenes Protokoll: Stand des Servers und wie es hier aussieht.
fn aktuell(a: &App) -> Option<(&Protokoll, Protokoll)> {
    let id = aktuelle_id(a)?;
    let p = a.stand.as_ref()?.protokolle.iter().find(|p| p.id == id)?;
    Some((p, a.entwuerfe.get(id).map(|e| logic::sicht(p, e)).unwrap_or_else(|| p.clone())))
}

fn entwurf(a: &mut App) -> Option<&mut Entwurf> {
    let id = aktuelle_id(a)?.to_string();
    let titel = a.stand.as_ref()?.protokolle.iter().find(|p| p.id == id)?.titel.clone();
    let e = a.entwuerfe.entry(id).or_default();
    e.titel = titel;
    Some(e)
}

fn zeile_aendern(a: &mut App, zeile: i64, f: impl FnOnce(&mut logic::Zeile)) {
    let Some(mut z) = aktuell(a).and_then(|(_, p)| p.zeilen.into_iter().find(|z| z.zeile == zeile)) else { return };
    f(&mut z);
    if let Some(e) = entwurf(a) {
        e.zeilen.insert(zeile, z);
        e.geaendert = true;
    }
}

fn zaehler_aendern(a: &mut App, key: &str, f: impl FnOnce(&mut logic::Zaehler)) {
    let Some(mut z) = aktuell(a).and_then(|(_, p)| p.zaehler.into_iter().find(|z| z.key() == key)) else { return };
    f(&mut z);
    if let Some(e) = entwurf(a) {
        e.zaehler.insert(key.to_string(), z);
        e.geaendert = true;
    }
}

/// Eine Ebene zurück über den Knopf, damit auch der Verlauf (Zurück-Taste) stimmt.
fn zurueck_klicken(a: std::cell::RefMut<App>) {
    let b = a.root.query_selector("[data-act=back]").ok().flatten().and_then(|b| b.dyn_into::<HtmlElement>().ok());
    drop(a);
    if let Some(b) = b {
        // erst nach dem laufenden Ereignis: der Klick-Empfänger ist nicht wiedereintrittsfähig
        spawn_local(async move { b.click() });
    }
}

/// Die Nummer gilt für alle Zählwerke eines Messpunkts.
fn punkt_aendern(a: &mut App, punkt: &str, f: impl Fn(&mut logic::Zaehler)) {
    let keys: Vec<String> = aktuell(a).map(|(_, p)| p.zaehler.iter().filter(|z| z.punkt == punkt).map(|z| z.key()).collect()).unwrap_or_default();
    for k in keys {
        zaehler_aendern(a, &k, &f);
    }
}

/// Formular „Zähler ergänzen“ übernehmen.
fn zaehler_dazu(a: &mut App) -> Result<(), String> {
    let wert = |n: &str| -> String {
        let Some(el) = a.root.query_selector(&format!("[data-n={n}]")).ok().flatten() else { return String::new() };
        match el.dyn_ref::<web_sys::HtmlSelectElement>() {
            Some(s) => s.value(),
            None => el.dyn_ref::<web_sys::HtmlInputElement>().map(|i| i.value()).unwrap_or_default(),
        }
        .trim()
        .to_string()
    };
    let (typ, raum, stelle, nummer) = (wert("typ"), wert("raum"), wert("stelle"), wert("nummer"));
    let art = a.stand.as_ref().and_then(|s| s.zaehlerarten.iter().find(|t| t.code == typ)).cloned().ok_or("Bitte die Zählerart wählen.")?;
    if nummer.is_empty() {
        return Err("Bitte die Zählernummer eingeben.".into());
    }
    let gleich = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_uppercase();
    if let Some((_, p)) = aktuell(a) {
        if let Some(z) = p.zaehler.iter().find(|z| gleich(&z.nummer) == gleich(&nummer) || gleich(&z.neue_nummer) == gleich(&nummer)) {
            return Err(format!("Diese Nummer steht schon bei {}.", z.name));
        }
    }
    let ort = [raum, stelle].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let id = format!("N{}-{:04}", js_sys::Date::now() as u64, (js_sys::Math::random() * 1e4) as u32);
    let e = entwurf(a).ok_or("Das Protokoll ist nicht mehr offen.")?;
    for z in logic::zaehler_neu(&art, &id, &ort, &nummer) {
        e.zaehler.insert(z.key(), z);
    }
    e.geaendert = true;
    Ok(())
}

/// Mangel der offenen Ansicht ändern.
fn mangel_aendern(a: &mut App, f: impl FnOnce(&mut Mangel)) {
    let Some(Ansicht::Mangel(id)) = a.weg.last().cloned() else { return };
    mangel_mit_id(a, &id, f);
}

fn mangel_mit_id(a: &mut App, id: &str, f: impl FnOnce(&mut Mangel)) {
    let Some(mut m) = aktuell(a).and_then(|(_, p)| p.maengel.into_iter().find(|m| m.id == id)) else { return };
    f(&mut m);
    if let Some(e) = entwurf(a) {
        e.maengel.insert(id.to_string(), m);
        e.geaendert = true;
    }
}

/// Neuer Mangel zu einer Zeile (0 = Ort von Hand); Ergebnis: Kennung.
fn mangel_neu(a: &mut App, zeile: i64) -> String {
    let id = format!("g{}-{:06}", js_sys::Date::now() as u64, (js_sys::Math::random() * 1e6) as u32);
    let z = aktuell(a).and_then(|(_, p)| p.zeilen.into_iter().find(|z| z.zeile == zeile)).unwrap_or_default();
    a.kategorie = a.stand.as_ref().and_then(|s| logic::kategorien(s, &z.bauteilart).first().filter(|k| k.bauteile.contains(&z.bauteilart)).map(|k| k.code.clone())).unwrap_or_default();
    // „geändert“ erst, wenn etwas drinsteht
    if let Some(e) = entwurf(a) {
        e.maengel.insert(id.clone(), Mangel { id: id.clone(), zeile: z.zeile, raum: z.raum, bauteil: z.bauteil, ..Default::default() });
    }
    id
}

fn verwerfen_wenn_leer(a: &mut App, id: &str) {
    if a.beschaeftigt {
        return; // ein Foto dazu ist noch unterwegs
    }
    if let Some(e) = entwurf(a) {
        if id.starts_with('g') && e.maengel.get(id).is_some_and(Mangel::leer) {
            e.maengel.remove(id);
        }
    }
}

/// Eingabe eines Felds übernehmen; true = die Anzeige hängt davon ab.
fn eingabe(a: &mut App, feld: &str, key: &str, wert: &str) -> bool {
    let w = wert.to_string();
    match feld {
        "z.bemerkung" => zeile_aendern(a, key.parse().unwrap_or(0), |z| z.bemerkung = w),
        "m.stand" => {
            zaehler_aendern(a, key, |z| {
                z.stand = logic::zahl(&w).ok();
                z.eingabe = Some(w);
            });
        }
        "m.nummer" => punkt_aendern(a, key, |z| z.neue_nummer = w.clone()),
        "m.getauscht" => punkt_aendern(a, key, |z| z.getauscht_am = w.clone()),
        "m.bemerkung" => zaehler_aendern(a, key, |z| z.bemerkung = w),
        "c.wert" | "c.bemerkung" => {
            let Some(mut c) = aktuell(a).and_then(|(_, p)| p.pruefpunkte.into_iter().find(|c| c.code == key)) else { return false };
            if feld == "c.bemerkung" {
                c.bemerkung = w;
            } else if c.art == "CHECK" && c.wert == w {
                c.wert.clear(); // noch einmal angetippt: wieder offen
            } else if c.art == "COUNT" {
                c.wert = w.chars().filter(char::is_ascii_digit).collect();
            } else {
                c.wert = w;
            }
            if let Some(e) = entwurf(a) {
                e.pruefpunkte.insert(key.to_string(), c);
                e.geaendert = true;
            }
        }
        "t.anwesend" => {
            let zeile: i64 = key.parse().unwrap_or(0);
            let Some(mut t) = aktuell(a).and_then(|(_, p)| p.teilnehmer.into_iter().find(|t| t.zeile == zeile)) else { return false };
            t.anwesend = !w.is_empty();
            if let Some(e) = entwurf(a) {
                e.teilnehmer.insert(zeile, t);
                e.geaendert = true;
            }
        }
        "bemerkungen" => {
            if let Some(e) = entwurf(a) {
                e.bemerkungen = Some(w);
                e.geaendert = true;
            }
        }
        "d.text" => mangel_aendern(a, |m| m.text = w),
        "d.raum" => mangel_aendern(a, |m| m.raum = w),
        "d.bauteil" => mangel_aendern(a, |m| m.bauteil = w),
        "d.intern" => mangel_aendern(a, |m| m.intern = w),
        "d.frist" => mangel_aendern(a, |m| m.frist = w),
        "d.verantwortung" => {
            let (stand, datum) = (a.stand.clone().unwrap_or_default(), aktuell(a).map(|(_, p)| p.datum).unwrap_or_default());
            mangel_aendern(a, |m| {
                if m.verantwortung != w {
                    m.frist = logic::frist(&stand, &datum, &m.baustein, &w);
                    m.verantwortung = w;
                }
            });
            return true;
        }
        _ => {}
    }
    false
}

// ---------- Fotos ----------

/// Ort eines Fotos („z:3“ Zeile, „m:MP1|1“ Zähler, „d:<Kennung>“ Mangel, „p“ Protokoll) als Text.
fn ort_text(p: &Protokoll, ort: &str) -> String {
    match ort.split_once(':') {
        Some(("z", k)) => p.zeilen.iter().find(|z| z.zeile.to_string() == k).map(|z| [z.raum.as_str(), z.bauteil.as_str()].join(", ")),
        Some(("m", k)) => p.zaehler.iter().find(|z| z.key() == k).map(|z| format!("Zähler {} {}", z.name, z.nummer)),
        Some(("d", k)) => p.maengel.iter().find(|m| m.id == k).map(|m| format!("Mangel {}", m.ort())),
        _ => Some("Protokoll".into()),
    }
    .unwrap_or_default()
    .trim_end_matches([' ', ','])
    .to_string()
}

fn fotos_am_ort(a: &mut App, ort: &str, f: impl FnOnce(&mut Vec<i64>)) {
    match ort.split_once(':') {
        Some(("z", k)) => zeile_aendern(a, k.parse().unwrap_or(0), |z| f(&mut z.fotos)),
        Some(("m", k)) => zaehler_aendern(a, k, |z| f(&mut z.fotos)),
        Some(("d", k)) => mangel_mit_id(a, k, |m| f(&mut m.fotos)),
        _ => {}
    }
}

/// Verweis entfernen; das Bild ist schon bei der Verwaltung bzw. im Ausgang.
fn foto_loesen(a: &mut App, ort: &str, nr: i64) {
    fotos_am_ort(a, ort, |l| l.retain(|n| *n != nr));
    a.status = format!("Foto {nr} steht nicht mehr am Protokoll. Das Bild selbst liegt bei der Verwaltung im DMS und lässt sich dort entfernen.");
    a.fehler = false;
}

async fn fotos(app: Shared, ort: String, files: Vec<web_sys::File>) {
    {
        let mut a = app.borrow_mut();
        a.beschaeftigt = true;
        a.status = "Foto wird gespeichert …".into();
        a.fehler = false;
        paint(&mut a);
    }
    let mut fehler = Vec::new();
    for f in files {
        let (gross, klein) = match foto(&f, BILD_PX, BILD_Q).await {
            Ok(x) => x,
            Err(e) => {
                fehler.push(e);
                continue;
            }
        };
        let (host, id, nr, wo) = {
            let a = app.borrow();
            let Some((s, p)) = aktuell(&a) else { break };
            (a.host.clone(), s.id.clone(), p.foto_nr + 1, ort_text(&p, &ort))
        };
        let zeit = ortszeit(&js_sys::Date::new(&JsValue::from_f64(f.last_modified())));
        let json = logic::nachricht_foto(&id, nr, &wo, &b64(&gross), &zeit);
        match gesendet(&host, logic::ART_FOTO, &json).await {
            Err(e) => {
                fehler.push(format!("Foto nicht gespeichert: {e}"));
                break;
            }
            Ok(msg) => {
                let mut a = app.borrow_mut();
                fotos_am_ort(&mut a, &ort, |l| l.push(nr));
                if let Some(e) = entwurf(&mut a) {
                    e.foto_nr = nr;
                }
                a.bilder.entry(id).or_default().insert(nr, Bild { vorschau: format!("data:image/jpeg;base64,{}", b64(&klein)), msg, ort: ort.clone() });
            }
        }
    }
    let host = app.borrow().host.clone();
    let ausgang = ausgang_laden(&host).await;
    {
        let mut a = app.borrow_mut();
        a.ausgang = ausgang;
        a.beschaeftigt = false;
        a.fehler = !fehler.is_empty();
        a.status = fehler.join(" · ");
        paint(&mut a);
    }
    speichern(&app, true).await;
}

// ---------- Senden ----------

/// Nachricht in den Ausgang der Hülle; Ergebnis: ihre Kennung.
async fn gesendet(host: &JsValue, art: &str, json: &str) -> Result<String, String> {
    let v = call(host, "send", &[JsValue::from_str(art), JsValue::from_str(json)]).await?;
    serde_json::from_str::<serde_json::Value>(&v.as_string().unwrap_or_default())
        .ok()
        .and_then(|e| e.get("id")?.as_str().map(String::from))
        .ok_or_else(|| "Ausgang ohne Nachrichten-ID".to_string())
}

async fn senden(app: Shared) {
    let stand: String = js_sys::Date::new_0().to_iso_string().into();
    let (host, id, json) = {
        let mut a = app.borrow_mut();
        let Some(id) = aktuelle_id(&a).map(String::from) else { return };
        let Some(e) = a.entwuerfe.get(&id).filter(|e| !e.leer()) else { return };
        let json = logic::nachricht(&id, e, &stand);
        a.beschaeftigt = true;
        a.status = "Wird gesendet …".into();
        a.fehler = false;
        paint(&mut a);
        (a.host.clone(), id, json)
    };
    let r = gesendet(&host, logic::ART, &json).await;
    let ausgang = ausgang_laden(&host).await;
    {
        let mut a = app.borrow_mut();
        a.beschaeftigt = false;
        a.ausgang = ausgang;
        match r {
            Err(e) => {
                a.status = format!("Nicht gesendet: {e}. Die Erfassung bleibt auf dem Gerät.");
                a.fehler = true;
            }
            Ok(msg) => {
                if let Some(e) = a.entwuerfe.get_mut(&id) {
                    (e.geaendert, e.gesendet, e.msg) = (false, stand, msg);
                }
                a.status.clear();
            }
        }
        paint(&mut a);
    }
    speichern(&app, false).await;
}

/// Drucken (oder als HTML-Datei speichern): vorher geht die Erfassung an die Verwaltung, damit dort
/// dieselbe Fassung liegt wie auf dem Papier – ohne Netz später von selbst.
async fn drucken(app: Shared, als_datei: bool) {
    let offen = {
        let a = app.borrow();
        aktuelle_id(&a).and_then(|id| a.entwuerfe.get(id)).is_some_and(|e| e.geaendert && !e.leer())
    };
    if offen {
        senden(app.clone()).await;
    }
    let datei = {
        let mut a = app.borrow_mut();
        if a.fehler && offen {
            return; // Meldung steht da
        }
        let Some((_, p)) = aktuell(&a) else { return };
        let fassung = fassung(&a, &p);
        let html = druck::datei(&p, a.stand.as_ref().unwrap_or(&Stand::default()), &zeit_de(&fassung));
        if let Some(e) = entwurf(&mut a) {
            e.gedruckt = fassung;
        }
        paint(&mut a);
        (format!("{}.html", p.id), html)
    };
    speichern(&app, false).await;
    let r = if als_datei { herunterladen(&datei.0, &datei.1) } else { web_sys::window().ok_or(JsValue::NULL).and_then(|w| w.print()) };
    match r {
        Err(_) => melde(&app, "Drucken ist hier nicht möglich. Bitte „Als HTML-Datei speichern“ und die Datei im Browser öffnen.", true),
        Ok(()) if als_datei => melde(&app, &format!("{} liegt unter „Downloads“. Im Browser öffnen und dort drucken.", datei.0), false),
        Ok(()) => {}
    }
}

fn herunterladen(name: &str, html: &str) -> Result<(), JsValue> {
    let doc = web_sys::window().and_then(|w| w.document()).ok_or(JsValue::NULL)?;
    let opt = web_sys::BlobPropertyBag::new();
    opt.set_type("text/html");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&js_sys::Array::of1(&JsValue::from_str(html)), &opt)?;
    let a: web_sys::HtmlAnchorElement = doc.create_element("a")?.unchecked_into();
    // die Adresse bleibt bis zum Schließen gültig; sofort freigegeben bricht Android den Download ab
    a.set_href(&web_sys::Url::create_object_url_with_blob(&blob)?);
    a.set_download(name);
    a.click();
    Ok(())
}

/// Fassung, die gerade zu sehen ist (ISO); leer = noch nichts erfasst.
fn fassung(a: &App, p: &Protokoll) -> String {
    let gesendet = a.entwuerfe.get(&p.id).map(|e| e.gesendet.clone()).unwrap_or_default();
    gesendet.max(p.uebernommen.clone())
}

/// ISO → TT.MM.JJJJ HH:MM (Ortszeit); leer bleibt leer.
fn zeit_de(iso: &str) -> String {
    if iso.is_empty() {
        return String::new();
    }
    let t = ortszeit(&js_sys::Date::new(&JsValue::from_str(iso)));
    format!("{} {}", logic::datum_de(&t), t.get(11..16).unwrap_or_default())
}

/// JJJJ-MM-TTTHH:MM (Ortszeit des Geräts)
fn ortszeit(d: &js_sys::Date) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}", d.get_full_year(), d.get_month() + 1, d.get_date(), d.get_hours(), d.get_minutes())
}

// ---------- Darstellung ----------

fn melde(app: &Shared, msg: &str, fehler: bool) {
    let mut a = app.borrow_mut();
    a.status = msg.to_string();
    a.fehler = fehler;
    paint(&mut a);
}

fn paint(a: &mut App) {
    let mut h = String::from("<div class=\"vg ablesen-modul uebergabe-modul\">");
    if !a.status.is_empty() {
        h.push_str(&format!("<p class=\"{}\" role=\"status\">{}</p>", if a.fehler { "status warn" } else { "status gut" }, esc(&a.status)));
    }
    h.push_str(&match (aktuell(a), a.weg.last()) {
        (Some((_, p)), Some(v)) => match v {
            Ansicht::Protokoll(_) => protokoll_html(a, &p),
            Ansicht::Raum(r) => raum_html(a, &p, r),
            Ansicht::Zaehler => zaehler_html(a, &p),
            Ansicht::ZaehlerNeu => zaehler_neu_html(a, &p),
            Ansicht::Pruefliste => pruefliste_html(&p),
            Ansicht::Maengel => maengel_html(a, &p),
            Ansicht::Mangel(id) => mangel_html(a, &p, id),
            Ansicht::Weiteres => weiteres_html(a, &p),
            Ansicht::Druck => druck_html(a, &p),
        },
        _ => liste_html(a),
    });
    h.push_str("</div>");
    a.root.set_inner_html(&h);
}

fn zurueck(text: &str) -> String {
    format!("<p><button class=\"ghost\" data-act=\"back\">‹ {}</button></p>", esc(text))
}

/// Zeile, die eine Ebene öffnet.
fn oeffner(ziel: &str, id: &str, titel: &str, meta: &str, marke: &str) -> String {
    format!(
        "<li><button class=\"zeile haus\" data-act=\"open\" data-ziel=\"{ziel}\" data-id=\"{}\"><span class=\"titel\"><strong>{}</strong><span class=\"meta\">{}</span></span>{marke}<span class=\"pfeil\" aria-hidden=\"true\">›</span></button></li>",
        esc(id),
        esc(titel),
        esc(meta)
    )
}

fn marke(fertig: usize, alle: usize) -> String {
    match (fertig, alle) {
        (_, 0) => String::new(),
        (f, a) if f >= a => "<span class=\"badge ok\">fertig</span>".into(),
        (f, a) => format!("<span class=\"badge\">{f} von {a}</span>"),
    }
}

fn liste_html(a: &App) -> String {
    let knopf = "<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"aktualisieren\">Protokolle und Textbausteine aktualisieren</button></p>";
    let mut h = String::new();
    let protokolle = a.stand.as_ref().map(|s| s.protokolle.as_slice()).unwrap_or_default();
    for (id, e) in a.entwuerfe.iter().filter(|(id, _)| !protokolle.iter().any(|p| &p.id == *id)) {
        h.push_str(&format!(
            "<div class=\"nachfrage\"><p><strong>{}</strong> ({}) ist nicht mehr offen. Hier steht noch Ungesendetes, das die Verwaltung nicht hat.</p><p class=\"knoepfe\"><button class=\"ghost\" data-act=\"verwerfen\" data-id=\"{}\">Ungesendetes verwerfen</button></p></div>",
            esc(&e.titel),
            esc(id),
            esc(id)
        ));
    }
    if protokolle.is_empty() {
        return format!("{h}<p class=\"leer\">Keine offenen Protokolle. Protokolle werden im Programm unter „Begehungen und Protokolle“ angelegt und vorbereitet; danach hier aktualisieren.</p>{knopf}");
    }
    h.push_str("<ul class=\"liste zaehler\">");
    for p in protokolle {
        let e = a.entwuerfe.get(&p.id);
        let m = if e.is_some_and(|e| e.geaendert) { "<span class=\"badge warn\">nicht gesendet</span>" } else { "" };
        h.push_str(&oeffner("protokoll", &p.id, &p.titel, &format!("{} · {}", logic::datum_de(&p.datum), p.id), m));
    }
    h.push_str("</ul>");
    h + knopf
}

fn protokoll_html(a: &App, p: &Protokoll) -> String {
    let mut h = zurueck("Protokolle") + &format!("<h2>{}</h2><p class=\"meta\">{} · {}</p>", esc(&p.titel), logic::datum_de(&p.datum), esc(&p.id));
    h.push_str(&versand_html(a, p));
    h.push_str("<ul class=\"liste zaehler\">");
    let raeume = logic::raeume(p);
    for (r, alle, fertig) in &raeume {
        let n = p.maengel.iter().filter(|m| &m.raum == r).count();
        let meta = match n {
            0 => String::new(),
            1 => "1 Mangel".into(),
            n => format!("{n} Mängel"),
        };
        h.push_str(&oeffner("raum", r, r, &meta, &marke(*fertig, *alle)));
    }
    h.push_str("</ul><ul class=\"liste zaehler\">");
    if !p.zaehler.is_empty() {
        h.push_str(&oeffner("zaehler", "", "Zählerstände", "", &marke(p.zaehler.iter().filter(|z| z.erledigt()).count(), p.zaehler.len())));
    }
    h.push_str(&oeffner("pruefliste", "", "Schlüssel und Prüfliste", "", &marke(p.pruefpunkte.iter().filter(|c| !c.wert.is_empty()).count(), p.pruefpunkte.len())));
    h.push_str(&oeffner("maengel", "", "Alle Mängel", "mit Verantwortung und Frist", &format!("<span class=\"badge\">{}</span>", p.maengel.len())));
    h.push_str(&oeffner("weiteres", "", "Anwesende, Vereinbarungen, weitere Fotos", "", ""));
    h.push_str(&oeffner("druck", "", "Drucken", "zum Unterschreiben vor Ort", ""));
    h.push_str("</ul>");
    if raeume.is_empty() {
        h.push_str("<p class=\"hinweis\">Das Protokoll hat noch keine Räume. Im Programm am Protokoll „Räume, Zähler und Teilnehmer übernehmen“ wählen, dann hier aktualisieren.</p>");
    }
    h + "<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"aktualisieren\">Aktualisieren</button></p>"
}

/// Stand der Übertragung, was noch fehlt und der Knopf zum Senden.
fn versand_html(a: &App, p: &Protokoll) -> String {
    let e = a.entwuerfe.get(&p.id).cloned().unwrap_or_default();
    let status = |msg: &str| a.ausgang.iter().find(|x| x.id == msg);
    let mut h = String::from("<div class=\"versand\">");
    let offen = logic::offen(p);
    if !offen.is_empty() {
        h.push_str(&format!("<p class=\"meta\">Noch offen: {}</p>", esc(&offen.join(" · "))));
    }
    if e.geaendert {
        h.push_str(&format!("<p class=\"knoepfe\"><button class=\"primary\" data-act=\"senden\"{}>An die Verwaltung senden</button></p><p class=\"meta\">Auf dem Gerät gespeichert. Senden geht beliebig oft, es gilt die letzte Fassung.</p>", if a.beschaeftigt { " disabled" } else { "" }));
    } else if !e.gesendet.is_empty() {
        let t = match status(&e.msg) {
            _ if p.uebernommen >= e.gesendet => "Von der Verwaltung übernommen.".to_string(),
            Some(x) if x.status == "wartet" => "Gespeichert. Geht von selbst hinaus, sobald Netz da ist.".into(),
            Some(x) if x.status == "abgewiesen" => format!("Abgewiesen: {}", x.fehler),
            _ => "Gesendet, noch nicht übernommen.".into(),
        };
        h.push_str(&format!("<p class=\"hinweis\">{}</p>", esc(&t)));
    }
    if e.geaendert && !e.gedruckt.is_empty() {
        h.push_str("<p class=\"status warn\">Seit dem Ausdruck geändert. Vor der Unterschrift bitte neu drucken.</p>");
    }
    let warten = a.bilder.get(&p.id).map(|b| b.values().filter(|b| status(&b.msg).is_some_and(|x| x.status == "wartet")).count()).unwrap_or(0);
    let abgewiesen = a.bilder.get(&p.id).map(|b| b.iter().filter(|(_, b)| status(&b.msg).is_some_and(|x| x.status == "abgewiesen")).map(|(n, _)| n.to_string()).collect::<Vec<_>>()).unwrap_or_default();
    if warten > 0 {
        h.push_str(&format!("<p class=\"meta\">{warten} {} auf Verbindung.</p>", if warten == 1 { "Foto wartet" } else { "Fotos warten" }));
    }
    if !abgewiesen.is_empty() {
        h.push_str(&format!("<p class=\"status warn\">Nicht angekommen, bitte noch einmal aufnehmen: Foto {}</p>", abgewiesen.join(", ")));
    }
    h + "</div>"
}

/// Fotos eines Orts mit Knopf zum Aufnehmen.
fn fotos_html(a: &App, p: &Protokoll, ort: &str, nummern: &[i64]) -> String {
    if !p.foto && nummern.is_empty() {
        return String::new();
    }
    let mut h = String::new();
    let bilder = a.bilder.get(&p.id);
    if !nummern.is_empty() {
        h.push_str("<ul class=\"fotos reihe\">");
        for n in nummern {
            let b = match bilder.and_then(|b| b.get(n)) {
                Some(b) => format!("<img alt=\"Foto {n}\" src=\"{}\">", esc(&b.vorschau)),
                None => String::new(),
            };
            let weg = if ort == "p" { String::new() } else { format!("<button class=\"ghost\" data-act=\"foto-weg\" data-ort=\"{}\" data-nr=\"{n}\" aria-label=\"Foto {n} hier entfernen\">✕</button>", esc(ort)) };
            h.push_str(&format!("<li>{b}<span class=\"meta\">Foto {n}</span>{weg}</li>"));
        }
        h.push_str("</ul>");
    }
    if p.foto {
        h.push_str(&format!(
            "<div class=\"dateiwahl\"><label class=\"button\">Foto aufnehmen<input type=\"file\" accept=\"image/*\" capture=\"environment\" data-act=\"dateien\" data-ort=\"{0}\" hidden></label>\
             <label class=\"button\">Bild auswählen<input type=\"file\" accept=\"image/*\" multiple data-act=\"dateien\" data-ort=\"{0}\" hidden></label></div>",
            esc(ort)
        ));
    }
    h
}

fn raum_html(a: &App, p: &Protokoll, raum: &str) -> String {
    let s = a.stand.as_ref();
    let mut h = zurueck("Übersicht") + &format!("<h2>{}</h2>", esc(raum));
    if let Some(r) = s.and_then(|s| s.zustaende.iter().find(|z| z.rest)) {
        let n = p.zeilen.iter().filter(|z| z.raum == raum && z.zustand.is_empty()).count();
        if n > 0 {
            h.push_str(&format!("<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"rest\" data-w=\"{}\">Rest „{}“ ({n})</button></p>", esc(&r.code), esc(&r.name)));
        }
    }
    for z in p.zeilen.iter().filter(|z| z.raum == raum) {
        h.push_str(&format!("<section class=\"bauteil\"><h3>{}</h3>", esc(if z.bauteil.is_empty() { "Raum allgemein" } else { &z.bauteil })));
        if !z.beschreibung.is_empty() {
            h.push_str(&format!("<p class=\"meta\">{}</p>", esc(&z.beschreibung)));
        }
        h.push_str("<div class=\"wahl\" role=\"group\" aria-label=\"Zustand\">");
        for x in s.iter().flat_map(|s| &s.zustaende) {
            let an = x.code == z.zustand;
            h.push_str(&format!(
                "<button class=\"chip{}\" aria-pressed=\"{an}\" data-act=\"zustand\" data-z=\"{}\" data-w=\"{}\">{}</button>",
                if an && x.mangel { " an mangel" } else if an { " an" } else { "" },
                z.zeile,
                esc(&x.code),
                esc(&x.name)
            ));
        }
        h.push_str("</div>");
        let maengel: Vec<&Mangel> = p.maengel.iter().filter(|m| m.zeile == z.zeile).collect();
        if !maengel.is_empty() {
            h.push_str("<ul class=\"liste zaehler\">");
            for m in maengel {
                h.push_str(&mangel_zeile(a, m, false));
            }
            h.push_str("</ul>");
        }
        h.push_str(&format!("<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"open\" data-ziel=\"neu\" data-id=\"{}\">+ Mangel</button></p>", z.zeile));
        h.push_str(&format!("<label>Bemerkung<input data-f=\"z.bemerkung\" data-k=\"{}\" autocomplete=\"off\" value=\"{}\"></label>", z.zeile, esc(&z.bemerkung)));
        h.push_str(&fotos_html(a, p, &format!("z:{}", z.zeile), &z.fotos));
        h.push_str("</section>");
    }
    // Mängel im Raum ohne Zeile
    let rest: Vec<&Mangel> = p.maengel.iter().filter(|m| m.raum == raum && !p.zeilen.iter().any(|z| z.zeile == m.zeile)).collect();
    if !rest.is_empty() {
        h.push_str("<h3>Weitere Mängel im Raum</h3><ul class=\"liste zaehler\">");
        for m in rest {
            h.push_str(&mangel_zeile(a, m, true));
        }
        h.push_str("</ul>");
    }
    h
}

fn verantwortung<'a>(a: &'a App, code: &'a str) -> &'a str {
    a.stand.as_ref().and_then(|s| s.verantwortung.iter().find(|v| v.code == code)).map(|v| v.name.as_str()).unwrap_or(code)
}

fn mangel_zeile(a: &App, m: &Mangel, ort: bool) -> String {
    let mut meta: Vec<String> = Vec::new();
    if ort {
        meta.push(m.ort());
    }
    if !m.verantwortung.is_empty() {
        meta.push(verantwortung(a, &m.verantwortung).to_string());
    }
    if !m.frist.is_empty() {
        meta.push(format!("bis {}", logic::datum_de(&m.frist)));
    }
    if !m.fotos.is_empty() {
        meta.push(format!("Foto {}", m.fotos.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")));
    }
    let marke = if m.text.trim().is_empty() || m.text.contains(logic::LUECKE) { "<span class=\"badge warn\">ausfüllen</span>" } else { "" };
    oeffner("mangel", &m.id, if m.text.trim().is_empty() { "ohne Beschreibung" } else { &m.text }, &meta.join(" · "), marke)
}

fn maengel_html(a: &App, p: &Protokoll) -> String {
    let mut h = zurueck("Übersicht") + "<h2>Mängel</h2>";
    if p.maengel.is_empty() {
        h.push_str("<p class=\"leer\">Noch keine Mängel erfasst.</p>");
    } else {
        h.push_str("<ul class=\"liste zaehler\">");
        for m in &p.maengel {
            h.push_str(&mangel_zeile(a, m, true));
        }
        h.push_str("</ul>");
    }
    h + "<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"open\" data-ziel=\"neu\" data-id=\"0\">+ Mangel an anderer Stelle (Keller, Balkon …)</button></p>"
}

fn mangel_html(a: &App, p: &Protokoll, id: &str) -> String {
    let Some(m) = p.maengel.iter().find(|m| m.id == id) else {
        return zurueck("Zurück") + "<p class=\"leer\">Diesen Mangel gibt es nicht mehr.</p>";
    };
    let leer = Stand::default();
    let s = a.stand.as_ref().unwrap_or(&leer);
    let mut h = zurueck("Fertig");
    if m.zeile > 0 {
        h.push_str(&format!("<h2>{}</h2>", esc(&m.ort())));
    } else {
        h.push_str(&format!(
            "<h2>Mangel</h2><div class=\"paar\"><label>Raum oder Stelle<input data-f=\"d.raum\" autocomplete=\"off\" value=\"{}\"></label><label>Bauteil<input data-f=\"d.bauteil\" autocomplete=\"off\" value=\"{}\"></label></div>",
            esc(&m.raum),
            esc(&m.bauteil)
        ));
    }
    let art = p.zeilen.iter().find(|z| z.zeile == m.zeile).map(|z| z.bauteilart.as_str()).unwrap_or_default();
    let kat = if a.kategorie.is_empty() { m.kategorie.as_str() } else { a.kategorie.as_str() };
    h.push_str("<p class=\"fototitel\">Textbaustein<span class=\"meta\">Füllt Beschreibung, Verantwortung und Frist. Alles lässt sich danach ändern.</span></p><div class=\"wahl\" role=\"group\" aria-label=\"Mängelkategorie\">");
    for k in logic::kategorien(s, art) {
        let an = k.code == kat;
        h.push_str(&format!("<button class=\"chip{}\" aria-pressed=\"{an}\" data-act=\"kategorie\" data-w=\"{}\">{}</button>", if an { " an" } else { "" }, esc(&k.code), esc(&k.name)));
    }
    h.push_str("</div>");
    if !kat.is_empty() {
        h.push_str("<ul class=\"liste bausteine\">");
        for t in logic::bausteine(s, &p.art, kat) {
            h.push_str(&format!(
                "<li><button class=\"zeile{}\" data-act=\"baustein\" data-w=\"{}\"><strong>{}</strong><span class=\"meta\">{}</span></button></li>",
                if t.code == m.baustein { " an" } else { "" },
                esc(&t.code),
                esc(&t.name),
                esc(&t.text)
            ));
        }
        h.push_str("</ul>");
    }
    h.push_str(&format!("<label>Beschreibung<textarea data-f=\"d.text\" rows=\"4\">{}</textarea></label>", esc(&m.text)));
    h.push_str(&format!("<p class=\"status warn\" data-hinweis{}>{LUECKE_HINWEIS}</p>", if m.text.contains(logic::LUECKE) { "" } else { " hidden" }));
    h.push_str("<div class=\"paar\"><label>Verantwortung<select data-f=\"d.verantwortung\"><option value=\"\">– wählen –</option>");
    for v in &s.verantwortung {
        h.push_str(&format!("<option value=\"{}\"{}>{}</option>", esc(&v.code), if v.code == m.verantwortung { " selected" } else { "" }, esc(&v.name)));
    }
    if !m.verantwortung.is_empty() && !s.verantwortung.iter().any(|v| v.code == m.verantwortung) {
        h.push_str(&format!("<option value=\"{0}\" selected>{0}</option>", esc(&m.verantwortung)));
    }
    h.push_str(&format!("</select></label><label>Frist<input type=\"date\" data-f=\"d.frist\" min=\"{}\" value=\"{}\"></label></div>", esc(&p.datum), esc(&m.frist)));
    h.push_str(&fotos_html(a, p, &format!("d:{}", m.id), &m.fotos));
    h.push_str(&format!("<label>Interne Bemerkung<span class=\"meta\">Steht nicht im Protokoll</span><textarea data-f=\"d.intern\" rows=\"2\">{}</textarea></label>", esc(&m.intern)));
    h + "<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"loeschen\">Mangel löschen</button></p>"
}

/// Hinweis zum eingegebenen Stand; leer = in Ordnung.
fn stand_hinweis(text: &str, letzter: Option<f64>) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    match (logic::zahl(text), letzter) {
        (Err(e), _) => format!("Stand nicht übernommen: {e}"),
        (Ok(v), Some(l)) if v < l => "Kleiner als der letzte Stand. Bitte Zählernummer und Stand vergleichen.".into(),
        _ => String::new(),
    }
}

/// Hinweis am Feld ändern, ohne neu zu zeichnen – sonst verliert das nächste Feld die Tastatur.
fn hinweis_setzen(a: &App, feld: &str, key: &str, wert: &str) {
    let text = match feld {
        "m.stand" => stand_hinweis(wert, aktuell(a).and_then(|(_, p)| p.zaehler.into_iter().find(|z| z.key() == key)).and_then(|z| z.vergleich())),
        "d.text" if wert.contains(logic::LUECKE) => LUECKE_HINWEIS.into(),
        "d.text" => String::new(),
        _ => return,
    };
    let Ok(felder) = a.root.query_selector_all("[data-f]") else { return };
    for i in 0..felder.length() {
        let Some(el) = felder.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else { continue };
        if el.get_attribute("data-f").as_deref() != Some(feld) || el.get_attribute("data-k").unwrap_or_default() != key {
            continue;
        }
        if let Some(p) = el.closest("label").ok().flatten().and_then(|l| l.next_element_sibling()).filter(|p| p.has_attribute("data-hinweis")) {
            p.set_text_content(Some(&text));
            let _ = if text.is_empty() { p.set_attribute("hidden", "") } else { p.remove_attribute("hidden") };
        }
    }
}

fn zaehler_html(a: &App, p: &Protokoll) -> String {
    let mut h = zurueck("Übersicht") + "<h2>Zählerstände</h2>";
    for (i, z) in p.zaehler.iter().enumerate() {
        let k = z.key();
        let erstes = i == 0 || p.zaehler[i - 1].punkt != z.punkt;
        let text = z.eingabe.clone().unwrap_or_else(|| z.stand.map(logic::zahl_de).unwrap_or_default());
        let hinweis = stand_hinweis(&text, z.vergleich());
        let nummer = if z.neu() { "ergänzt" } else { z.nummer.as_str() };
        let wo = [nummer, z.ort.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let zuletzt = z.letzter.map(|l| format!("zuletzt {} am {}", logic::zahl_de(l), logic::datum_de(&z.letzter_am))).unwrap_or_else(|| "noch kein Stand".into());
        h.push_str(&format!(
            "<section class=\"bauteil anmerkung\"><h3>{}</h3><p class=\"meta\">{}</p>{6}<label>Stand<span class=\"stand\"><input data-f=\"m.stand\" data-k=\"{2}\" inputmode=\"decimal\" autocomplete=\"off\" value=\"{3}\"><span>{4}</span></span><span class=\"meta\">{5}</span></label>",
            esc(&z.name),
            esc(&wo),
            esc(&k),
            esc(&text),
            esc(&z.einheit),
            esc(&zuletzt),
            if erstes && a.stand.as_ref().is_some_and(|s| !s.zaehlerarten.is_empty()) { nummer_html(p, z) } else { String::new() }
        ));
        h.push_str(&format!("<p class=\"status warn\" data-hinweis{}>{}</p>", if hinweis.is_empty() { " hidden" } else { "" }, esc(&hinweis)));
        h.push_str(&format!("<label>Bemerkung<span class=\"meta\">Ohne Stand: warum, z. B. „nicht zugänglich“</span><input data-f=\"m.bemerkung\" data-k=\"{}\" autocomplete=\"off\" value=\"{}\"></label>", esc(&k), esc(&z.bemerkung)));
        h.push_str(&fotos_html(a, p, &format!("m:{k}"), &z.fotos));
        if z.neu() && erstes {
            h.push_str(&format!("<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"zaehler-weg\" data-k=\"{}\">Zähler wieder entfernen</button></p>", esc(&z.punkt)));
        }
        h.push_str("</section>");
    }
    if a.stand.as_ref().is_some_and(|s| !s.zaehlerarten.is_empty()) {
        h.push_str("<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"open\" data-ziel=\"zaehler-neu\">+ Zähler ergänzen</button></p>");
    }
    h
}

/// Nummer stimmt nicht: getauscht oder falsch eingetragen; beim ergänzten Zähler nur die Nummer.
fn nummer_html(p: &Protokoll, z: &logic::Zaehler) -> String {
    let k = esc(&z.punkt);
    let mut h = String::new();
    if !z.neu() {
        h.push_str("<div class=\"wahl\" role=\"group\" aria-label=\"Nummer stimmt nicht\">");
        for (w, t) in [(logic::GETAUSCHT, "Zähler getauscht"), (logic::BERICHTIGT, "Nummer falsch")] {
            let an = z.nummer_art == w;
            h.push_str(&format!("<button class=\"chip{}\" aria-pressed=\"{an}\" data-act=\"nummer-art\" data-k=\"{k}\" data-w=\"{w}\">{t}</button>", if an { " an" } else { "" }));
        }
        h.push_str("</div>");
    }
    if !z.nummer_art.is_empty() {
        h.push_str(&format!("<label>{}<input data-f=\"m.nummer\" data-k=\"{k}\" autocomplete=\"off\" value=\"{}\"></label>", if z.nummer_art == logic::BERICHTIGT { "Richtige Zählernummer" } else { "Neue Zählernummer" }, esc(&z.neue_nummer)));
    }
    if z.nummer_art == logic::GETAUSCHT {
        h.push_str(&format!(
            "<label>Getauscht am<span class=\"meta\">Wenn bekannt. Ohne Datum zählt der neue Zähler ab heute mit dem Stand unten.</span><input type=\"date\" data-f=\"m.getauscht\" data-k=\"{k}\" max=\"{}\" value=\"{}\"></label>",
            esc(&p.datum),
            esc(&z.getauscht_am)
        ));
    }
    h
}

fn zaehler_neu_html(a: &App, p: &Protokoll) -> String {
    let mut h = zurueck("Zählerstände") + "<h2>Zähler ergänzen</h2><p class=\"meta\">Für einen Zähler, der nicht in der Liste steht. Beim Abschluss des Protokolls wird er im Programm angelegt.</p><label>Zählerart<select data-n=\"typ\"><option value=\"\">– wählen –</option>";
    for t in a.stand.iter().flat_map(|s| &s.zaehlerarten) {
        h.push_str(&format!("<option value=\"{}\">{}</option>", esc(&t.code), esc(&t.name)));
    }
    h.push_str("</select></label><label>Raum<select data-n=\"raum\"><option value=\"\">anderer Ort</option>");
    for (r, _, _) in logic::raeume(p) {
        h.push_str(&format!("<option>{}</option>", esc(&r)));
    }
    h + "</select></label><label>Genaue Stelle<span class=\"meta\">Wenn nötig, z. B. „unter der Spüle“ oder „Keller“</span><input data-n=\"stelle\" autocomplete=\"off\"></label>\
         <label>Zählernummer<input data-n=\"nummer\" autocomplete=\"off\"></label><p class=\"status warn\" data-hinweis hidden></p>\
         <p class=\"knoepfe\"><button class=\"primary\" data-act=\"zaehler-dazu\">Übernehmen</button></p><p class=\"meta\">Stand und Foto danach in der Liste.</p>"
}

fn pruefliste_html(p: &Protokoll) -> String {
    let mut h = zurueck("Übersicht") + "<h2>Schlüssel und Prüfliste</h2>";
    for c in &p.pruefpunkte {
        h.push_str(&format!("<section class=\"bauteil\"><h3>{}</h3>", esc(&c.name)));
        if !c.hinweis.is_empty() {
            h.push_str(&format!("<p class=\"meta\">{}</p>", esc(&c.hinweis)));
        }
        let k = esc(&c.code);
        match c.art.as_str() {
            "CHECK" => {
                h.push_str("<div class=\"wahl\">");
                for w in ["ja", "nein"] {
                    let an = c.wert == w;
                    h.push_str(&format!("<button class=\"chip{}\" aria-pressed=\"{an}\" data-act=\"wert\" data-k=\"{k}\" data-w=\"{w}\">{w}</button>", if an { " an" } else { "" }));
                }
                h.push_str("</div>");
            }
            "COUNT" => h.push_str(&format!("<label>Anzahl<input data-f=\"c.wert\" data-k=\"{k}\" inputmode=\"numeric\" autocomplete=\"off\" value=\"{}\"></label>", esc(&c.wert))),
            _ => h.push_str(&format!("<label>Angabe<textarea data-f=\"c.wert\" data-k=\"{k}\" rows=\"2\">{}</textarea></label>", esc(&c.wert))),
        }
        h.push_str(&format!("<label>Bemerkung<input data-f=\"c.bemerkung\" data-k=\"{k}\" autocomplete=\"off\" value=\"{}\"></label></section>", esc(&c.bemerkung)));
    }
    h
}

fn druck_html(a: &App, p: &Protokoll) -> String {
    let leer = Stand::default();
    let geaendert = a.entwuerfe.get(&p.id).is_some_and(|e| e.geaendert);
    let sperre = if a.beschaeftigt { " disabled" } else { "" };
    let mut h = zurueck("Übersicht");
    let offen = logic::offen(p);
    if !offen.is_empty() {
        h.push_str(&format!("<p class=\"status warn\">Noch offen: {}</p>", esc(&offen.join(" · "))));
    }
    h.push_str(&format!("<p class=\"knoepfe\"><button class=\"primary\" data-act=\"drucken\"{sperre}>Drucken</button> <button class=\"ghost\" data-act=\"datei\"{sperre}>Als HTML-Datei speichern</button></p>"));
    if geaendert {
        h.push_str("<p class=\"meta\">Die Erfassung geht dabei auch an die Verwaltung, ohne Netz später von selbst.</p>");
    }
    let fassung = if geaendert { String::new() } else { zeit_de(&fassung(a, p)) };
    h.push_str(&format!("<style>{}</style><div class=\"papier\">{}</div>", druck::CSS, druck::blatt(p, a.stand.as_ref().unwrap_or(&leer), &fassung)));
    h
}

fn weiteres_html(a: &App, p: &Protokoll) -> String {
    let mut h = zurueck("Übersicht") + "<h2>Anwesende</h2><ul class=\"liste anwesend\">";
    for t in &p.teilnehmer {
        h.push_str(&format!(
            "<li><label><input type=\"checkbox\" data-f=\"t.anwesend\" data-k=\"{}\"{}> {} <span class=\"meta\">{}</span></label></li>",
            t.zeile,
            if t.anwesend { " checked" } else { "" },
            esc(&t.name),
            esc(&t.rolle)
        ));
    }
    h.push_str(&format!("</ul><h2>Bemerkungen und Vereinbarungen</h2><label><span class=\"meta\">Steht im Protokoll vor den Unterschriften</span><textarea data-f=\"bemerkungen\" rows=\"6\">{}</textarea></label>", esc(&p.bemerkungen)));
    let nummern: Vec<i64> = a.bilder.get(&p.id).map(|b| b.iter().filter(|(_, b)| b.ort == "p").map(|(n, _)| *n).collect()).unwrap_or_default();
    let fotos = fotos_html(a, p, "p", &nummern);
    if !fotos.is_empty() {
        h.push_str(&format!("<h2>Weitere Fotos</h2><p class=\"meta\">Zum ganzen Protokoll, z. B. die unterschriebenen Seiten</p>{fotos}"));
    }
    h
}
