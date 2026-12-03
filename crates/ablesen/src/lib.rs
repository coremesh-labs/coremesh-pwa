//! Modul „Ablesen“ (id „ablesen“) der App CoreMesh Connect: Zähler im Rundgang ablesen.
//!
//! Der Server liefert die Zähler über die Startdatei (host.stand): je Gebäude die Messpunkte mit
//! Gerät, Nummer, Weg, Zählwerken und letzten Ständen. Damit geht der Rundgang ohne Netz – auch
//! die Prüfung (kleiner als zuletzt, ungewöhnlich viel). Jede Ablesung geht als eine Nachricht
//! ABLESUNG über den Rückkanal (host.send), mit Fotos; ohne Netz wartet sie im Ausgang der Hülle.
//! Was der Server übernommen hat, erkennt das Modul an den Ständen der nächsten Startdatei.
//!
//! Das Modul braucht keine Datasets. Es zeigt alle Zähler des Rundgangs – gedacht für die
//! Verwaltung und den Hausmeister, nicht für Mieter.

mod logic;

use logic::{Ablesung, Ausgang, Befund, Foto, Punkt, Rundgang, Zustand};
use modulhilfe::{b64, call, foto};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement};

/// Fotos: längste Seite in Pixeln und JPEG-Qualität – die Zählernummer bleibt lesbar.
const BILD_PX: u32 = 1600;
const BILD_Q: f64 = 0.8;
const MAX_FOTOS: usize = 4;
const SPEICHER: &str = "ablesungen";
/// aufgeklappte Gebäude (Namen)
const SPEICHER_OFFEN: &str = "aufgeklappt";

/// Eingaben zum offenen Zähler; überstehen das Neuzeichnen.
#[derive(Default)]
struct Eingabe {
    datum: String,
    art: String,
    bemerkung: String,
    werte: BTreeMap<String, String>,
    fotos: Vec<Foto>,
    /// Nachfragen, die mit „Trotzdem senden“ bestätigt werden
    fragen: Vec<String>,
}

struct App {
    host: JsValue,
    root: HtmlElement,
    /// None = der Server liefert keine Zähler (ältere Hülle bzw. Server, noch nicht veröffentlicht)
    rundgang: Option<Rundgang>,
    eigene: Vec<Ablesung>,
    ausgang: Vec<Ausgang>,
    /// aufgeklappte Gebäude, auf dem Gerät gemerkt
    aufgeklappt: Vec<String>,
    /// offener Messpunkt; None = Liste
    offen: Option<String>,
    eingabe: Eingabe,
    /// im Rundgang gewähltes Datum und Ableseart gelten für den nächsten Zähler weiter
    datum: String,
    art: String,
    status: String,
    fehler: bool,
    beschaeftigt: bool,
}

type Shared = Rc<RefCell<App>>;

/// Einstieg (Modulvertrag: `mount(host, root)`).
#[wasm_bindgen(js_name = mount)]
pub async fn mount_ablesen(host: JsValue, root: HtmlElement) -> Result<(), JsValue> {
    let app: Shared = Rc::new(RefCell::new(App {
        host,
        root,
        rundgang: None,
        eigene: Vec::new(),
        ausgang: Vec::new(),
        aufgeklappt: Vec::new(),
        offen: None,
        eingabe: Eingabe::default(),
        datum: String::new(),
        art: String::new(),
        status: String::new(),
        fehler: false,
        beschaeftigt: false,
    }));
    let host = app.borrow().host.clone();
    if let Ok(v) = call(&host, "store_get", &[JsValue::from_str(SPEICHER_OFFEN)]).await {
        app.borrow_mut().aufgeklappt = v.as_string().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    }
    install_listeners(&app)?;
    laden(&app, false).await;
    Ok(())
}

// ---------- Laden und Speichern ----------

/// neu = true: vorher den Stand beim Server holen.
async fn laden(app: &Shared, neu: bool) {
    let host = app.borrow().host.clone();
    let eigene: Vec<Ablesung> = match call(&host, "store_get", &[JsValue::from_str(SPEICHER)]).await {
        Ok(v) => v.as_string().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let ausgang = ausgang_laden(&host).await;
    let rundgang = match call(&host, "stand", &[JsValue::from_bool(neu)]).await {
        Ok(v) => v.as_string().and_then(|j| logic::stand_lesen(&j)),
        Err(_) => None,
    };
    let geaendert = {
        let mut a = app.borrow_mut();
        merke_eingaben(&mut a);
        a.eigene = eigene;
        a.ausgang = ausgang;
        if rundgang.is_some() || !neu {
            a.rundgang = rundgang;
        }
        a.beschaeftigt = false;
        a.status.clear();
        let App { eigene, rundgang, ausgang, .. } = &mut *a;
        let g = rundgang.as_ref().is_some_and(|r| logic::aufraeumen(eigene, r, ausgang, &heute()));
        paint(&mut a);
        g
    };
    if geaendert {
        let _ = speichern(app).await;
    }
}

async fn ausgang_laden(host: &JsValue) -> Vec<Ausgang> {
    match call(host, "ausgang", &[]).await {
        Ok(v) => v.as_string().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

async fn speichern(app: &Shared) -> Result<(), String> {
    let (host, json) = {
        let a = app.borrow();
        (a.host.clone(), serde_json::to_string(&a.eigene).unwrap_or_else(|_| "[]".into()))
    };
    let ok = call(&host, "store_put", &[JsValue::from_str(SPEICHER), JsValue::from_str(&json)]).await?;
    if ok.as_bool() == Some(false) {
        return Err("Speicher des Browsers voll bzw. gesperrt".into());
    }
    Ok(())
}

// ---------- Ereignisse ----------

fn install_listeners(app: &Shared) -> Result<(), JsValue> {
    let root = app.borrow().root.clone();
    let a = app.clone();
    let on_click = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
        let Some(el) = closest_action(&ev) else { return };
        let act = el.get_attribute("data-act").unwrap_or_default();
        if a.borrow().beschaeftigt && act != "dateien" {
            return;
        }
        match act.as_str() {
            "oeffnen" => oeffnen(&a, el.get_attribute("data-id")),
            "liste" => oeffnen(&a, None),
            "gruppe" => umklappen(&a, el.get_attribute("data-name").unwrap_or_default()),
            "weg" => {
                let i: usize = el.get_attribute("data-i").and_then(|x| x.parse().ok()).unwrap_or(usize::MAX);
                let mut x = a.borrow_mut();
                merke_eingaben(&mut x);
                if i < x.eingabe.fotos.len() {
                    x.eingabe.fotos.remove(i);
                }
                paint(&mut x);
            }
            "senden" => spawn_local(senden(a.clone(), false)),
            "trotzdem" => spawn_local(senden(a.clone(), true)),
            "aendern" => {
                let mut x = a.borrow_mut();
                merke_eingaben(&mut x);
                x.eingabe.fragen.clear();
                paint(&mut x);
            }
            "aktualisieren" => {
                let a2 = a.clone();
                set_status(&a, "Zähler werden geholt …", false, true);
                spawn_local(async move { laden(&a2, true).await });
            }
            _ => {}
        }
    });
    root.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref())?;
    on_click.forget();

    let a = app.clone();
    let on_change = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
        let Some(t) = ev.target() else { return };
        if let Some(input) = t.dyn_ref::<web_sys::HtmlInputElement>() {
            if input.get_attribute("data-act").as_deref() == Some("dateien") {
                let Some(list) = input.files() else { return };
                let files: Vec<web_sys::File> = (0..list.length()).filter_map(|i| list.get(i)).collect();
                input.set_value("");
                spawn_local(fotos_lesen(a.clone(), files));
                return;
            }
        }
        // Ableseart gewechselt: Fotos gibt es je nach Art; andere Eingaben: Nachfrage ist überholt
        let art = t.dyn_ref::<web_sys::HtmlSelectElement>().is_some();
        let mut x = a.borrow_mut();
        if art || !x.eingabe.fragen.is_empty() {
            merke_eingaben(&mut x);
            x.eingabe.fragen.clear();
            paint(&mut x);
        }
    });
    root.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref())?;
    on_change.forget();
    Ok(())
}

fn closest_action(ev: &Event) -> Option<web_sys::Element> {
    let target = ev.target()?.dyn_into::<web_sys::Element>().ok()?;
    target.closest("[data-act]").ok().flatten()
}

/// Gebäude auf- bzw. zuklappen; das Gerät merkt es sich.
fn umklappen(app: &Shared, name: String) {
    let (host, json) = {
        let mut a = app.borrow_mut();
        match a.aufgeklappt.iter().position(|x| *x == name) {
            Some(i) => {
                a.aufgeklappt.remove(i);
            }
            None => a.aufgeklappt.push(name),
        }
        paint(&mut a);
        (a.host.clone(), serde_json::to_string(&a.aufgeklappt).unwrap_or_default())
    };
    spawn_local(async move {
        let _ = call(&host, "store_put", &[JsValue::from_str(SPEICHER_OFFEN), JsValue::from_str(&json)]).await;
    });
}

fn oeffnen(app: &Shared, id: Option<String>) {
    let mut a = app.borrow_mut();
    if a.datum.is_empty() {
        a.datum = heute();
    }
    if a.art.is_empty() {
        a.art = a.rundgang.as_ref().and_then(|r| r.arten.first()).map(|x| x.code.clone()).unwrap_or_default();
    }
    a.eingabe = Eingabe { datum: a.datum.clone(), art: a.art.clone(), ..Default::default() };
    a.offen = id;
    a.status.clear();
    paint(&mut a);
    let _ = a.root.scroll_into_view_with_bool(true);
}

async fn fotos_lesen(app: Shared, files: Vec<web_sys::File>) {
    set_status(&app, "Foto wird vorbereitet …", false, true);
    let mut fehler = Vec::new();
    for f in files {
        if app.borrow().eingabe.fotos.len() >= MAX_FOTOS {
            fehler.push(format!("höchstens {MAX_FOTOS} Fotos je Zähler"));
            break;
        }
        match foto(&f, BILD_PX, BILD_Q).await {
            Ok((gross, klein)) => {
                let mut a = app.borrow_mut();
                let name = format!("zaehler-{}-{}.jpg", a.offen.clone().unwrap_or_default().to_lowercase(), a.eingabe.fotos.len() + 1);
                a.eingabe.fotos.push(Foto { name, inhalt: b64(&gross), aufgenommen: ortszeit(&js_sys::Date::new(&JsValue::from_f64(f.last_modified()))), vorschau: format!("data:image/jpeg;base64,{}", b64(&klein)) });
            }
            Err(e) => fehler.push(e),
        }
    }
    let msg = fehler.join(" · ");
    set_status(&app, &msg, !msg.is_empty(), false);
}

// ---------- Senden ----------

/// Eingabe prüfen; Fehler halten an, Ungewöhnliches fragt einmal nach.
fn geprueft(a: &App, p: &Punkt) -> Result<(Vec<(String, f64)>, Vec<String>), String> {
    let e = &a.eingabe;
    if e.datum.is_empty() || e.datum > heute() {
        return Err("Ablesedatum fehlt oder liegt in der Zukunft.".into());
    }
    let (mut staende, mut fehler, mut fragen) = (Vec::new(), Vec::new(), Vec::new());
    for z in &p.zaehlwerke {
        let text = e.werte.get(&z.code).map(|s| s.trim()).unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        match logic::zahl(text, z.stellen) {
            Err(x) => fehler.push(format!("{}: {x}", z.name)),
            Ok(w) => {
                for b in logic::pruefen(p, z, &logic::staende(p, z, &a.eigene, &a.ausgang), &e.datum, &e.art, w) {
                    match b {
                        Befund::Fehler(t) => fehler.push(t),
                        Befund::Frage(t) => fragen.push(t),
                    }
                }
                staende.push((z.code.clone(), w));
            }
        }
    }
    if !fehler.is_empty() {
        return Err(fehler.join(" · "));
    }
    if staende.is_empty() {
        return Err("Bitte den Zählerstand eingeben.".into());
    }
    if staende.len() < p.zaehlwerke.len() {
        fragen.push(format!("Nur {} von {} Zählwerken ausgefüllt", staende.len(), p.zaehlwerke.len()));
    }
    Ok((staende, fragen))
}

async fn senden(app: Shared, bestaetigt: bool) {
    let (host, punkt, staende, json) = {
        let mut a = app.borrow_mut();
        merke_eingaben(&mut a);
        let Some(p) = a.offen.as_ref().and_then(|id| logic::punkt(a.rundgang.as_ref()?, id)).cloned() else { return };
        let staende = match geprueft(&a, &p) {
            Err(e) => {
                a.eingabe.fragen.clear();
                a.status = e;
                a.fehler = true;
                paint(&mut a);
                let _ = a.root.scroll_into_view_with_bool(true);
                return;
            }
            Ok((s, fragen)) if fragen.is_empty() || bestaetigt => s,
            Ok((_, fragen)) => {
                a.eingabe.fragen = fragen;
                a.status.clear();
                paint(&mut a);
                return;
            }
        };
        let fotos: &[Foto] = if foto_moeglich(&a) { &a.eingabe.fotos } else { &[] };
        let json = logic::nachricht(&p, &a.eingabe.datum, &uhrzeit(), &a.eingabe.art, &staende, &a.eingabe.bemerkung, fotos);
        a.beschaeftigt = true;
        a.status = "Wird gespeichert …".into();
        a.fehler = false;
        paint(&mut a);
        (a.host.clone(), p, staende, json)
    };
    let id = match call(&host, "send", &[JsValue::from_str(logic::ART), JsValue::from_str(&json)]).await {
        Ok(v) => serde_json::from_str::<serde_json::Value>(&v.as_string().unwrap_or_default())
            .ok()
            .and_then(|e| e.get("id")?.as_str().map(String::from))
            .ok_or_else(|| "Ausgang ohne Nachrichten-ID".to_string()),
        Err(e) => Err(e),
    };
    let id = match id {
        Ok(id) => id,
        Err(e) => return set_status(&app, &format!("Nicht gesendet: {e}"), true, false),
    };
    {
        let mut a = app.borrow_mut();
        let neu = Ablesung { msg: id, geraet: punkt.geraet.clone(), datum: a.eingabe.datum.clone(), art: a.eingabe.art.clone(), staende, fotos: a.eingabe.fotos.len() };
        logic::merken(&mut a.eigene, neu);
        a.datum = a.eingabe.datum.clone();
        a.art = a.eingabe.art.clone();
    }
    // die Nachricht ist unterwegs; nur die Anzeige auf diesem Gerät hängt am Speicher
    let hinweis = speichern(&app).await.err().map(|e| format!(" ({e})")).unwrap_or_default();
    let ausgang = ausgang_laden(&host).await;
    let mut a = app.borrow_mut();
    a.ausgang = ausgang;
    a.beschaeftigt = false;
    a.offen = None;
    a.eingabe = Eingabe::default();
    a.fehler = false;
    a.status = format!("{} abgelesen.{hinweis}", punkt.name);
    paint(&mut a);
    let _ = a.root.scroll_into_view_with_bool(true);
}

// ---------- Zeit ----------

/// Tag und Uhrzeit des Geräts (Ortszeit).
fn heute() -> String {
    ortszeit(&js_sys::Date::new_0())[..10].to_string()
}

fn uhrzeit() -> String {
    ortszeit(&js_sys::Date::new_0())[11..].to_string()
}

/// JJJJ-MM-TTTHH:MM
fn ortszeit(d: &js_sys::Date) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}", d.get_full_year(), d.get_month() + 1, d.get_date(), d.get_hours(), d.get_minutes())
}

// ---------- Darstellung ----------

fn set_status(app: &Shared, msg: &str, fehler: bool, beschaeftigt: bool) {
    let mut a = app.borrow_mut();
    merke_eingaben(&mut a);
    a.status = msg.to_string();
    a.fehler = fehler;
    a.beschaeftigt = beschaeftigt;
    paint(&mut a);
}

/// Eingaben aus dem Formular übernehmen, bevor neu gezeichnet wird.
fn merke_eingaben(a: &mut App) {
    let wert = |sel: &str| -> Option<String> {
        let el = a.root.query_selector(sel).ok().flatten()?;
        if let Some(i) = el.dyn_ref::<web_sys::HtmlInputElement>() {
            return Some(i.value());
        }
        if let Some(s) = el.dyn_ref::<web_sys::HtmlSelectElement>() {
            return Some(s.value());
        }
        el.dyn_ref::<web_sys::HtmlTextAreaElement>().map(|t| t.value())
    };
    let (datum, art, bemerkung) = (wert("[name=datum]"), wert("[name=art]"), wert("[name=bemerkung]"));
    let mut werte = Vec::new();
    if let Some(p) = a.offen.as_ref().and_then(|id| logic::punkt(a.rundgang.as_ref()?, id)) {
        for (i, z) in p.zaehlwerke.iter().enumerate() {
            if let Some(v) = wert(&format!("[name=stand{i}]")) {
                werte.push((z.code.clone(), v));
            }
        }
    }
    let e = &mut a.eingabe;
    e.datum = datum.unwrap_or_else(|| std::mem::take(&mut e.datum));
    e.art = art.unwrap_or_else(|| std::mem::take(&mut e.art));
    e.bemerkung = bemerkung.unwrap_or_else(|| std::mem::take(&mut e.bemerkung));
    e.werte.extend(werte);
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn paint(a: &mut App) {
    a.root.set_inner_html(&render(a));
}

fn render(a: &App) -> String {
    let mut h = String::from("<div class=\"vg ablesen-modul\">");
    if !a.status.is_empty() {
        h.push_str(&format!("<p class=\"{}\" role=\"status\">{}</p>", if a.fehler { "status warn" } else { "status gut" }, esc(&a.status)));
    }
    match a.offen.as_ref().and_then(|id| logic::punkt(a.rundgang.as_ref()?, id)) {
        Some(p) => h.push_str(&punkt_html(a, p)),
        None => h.push_str(&liste_html(a)),
    }
    h.push_str("</div>");
    h
}

fn liste_html(a: &App) -> String {
    let knopf = "<p class=\"knoepfe\"><button class=\"ghost\" data-act=\"aktualisieren\">Zähler aktualisieren</button></p>";
    let Some(r) = a.rundgang.as_ref().filter(|r| !r.gebaeude.is_empty()) else {
        return format!("<p class=\"leer\">Noch keine Zähler da. Die Verwaltung legt fest, welche Zähler im Rundgang stehen.</p>{knopf}");
    };
    let tag = heute();
    let mut h = String::new();
    for g in &r.gebaeude {
        let fertig = |p: &&Punkt| logic::erledigt(p, &a.eigene, &a.ausgang, &tag);
        let n = g.punkte.iter().filter(fertig).count();
        let faellig = g.punkte.iter().filter(|p| !fertig(p) && logic::faellig(p, &tag)).count();
        let auf = r.gebaeude.len() == 1 || a.aufgeklappt.contains(&g.name);
        h.push_str(&format!(
            "<section class=\"gruppe\"><button class=\"gruppenkopf\" data-act=\"gruppe\" data-name=\"{}\" aria-expanded=\"{auf}\"><span class=\"pfeil\" aria-hidden=\"true\">›</span>\
             <span class=\"titel\">{}<span class=\"meta\">{n} von {} abgelesen</span></span>{}</button>",
            esc(&g.name),
            esc(if g.name.is_empty() { "Ohne Lage" } else { &g.name }),
            g.punkte.len(),
            if faellig > 0 { format!("<span class=\"badge warn\">{faellig} fällig</span>") } else { String::new() }
        ));
        if auf {
            h.push_str("<ul class=\"liste zaehler\">");
            for p in &g.punkte {
                h.push_str(&zeile_html(a, p, &tag));
            }
            h.push_str("</ul>");
        }
        h.push_str("</section>");
    }
    h.push_str(knopf);
    h
}

fn zeile_html(a: &App, p: &Punkt, tag: &str) -> String {
    let eigene = a.eigene.iter().find(|x| x.geraet == p.geraet);
    let marke = match eigene.map(|x| logic::zustand(x, Some(p), &a.ausgang)) {
        Some(Zustand::Wartet) => "<span class=\"badge\">wartet auf Verbindung</span>".to_string(),
        Some(Zustand::Abgewiesen) => "<span class=\"badge warn\">abgewiesen</span>".into(),
        Some(Zustand::Gesendet) => "<span class=\"badge\">gesendet</span>".into(),
        _ if logic::erledigt(p, &a.eigene, &a.ausgang, tag) => "<span class=\"badge ok\">abgelesen</span>".into(),
        _ if logic::faellig(p, tag) => format!("<span class=\"badge warn\">fällig {}</span>", logic::datum_de(&p.faellig)),
        _ => String::new(),
    };
    let letzte = p
        .zaehlwerke
        .iter()
        .filter_map(|z| logic::staende(p, z, &a.eigene, &a.ausgang).into_iter().next().map(|s| (z, s)))
        .map(|(z, s)| format!("{} {} am {}", logic::zahl_de(s.stand, z.stellen), z.einheit, logic::datum_de(&s.am)))
        .collect::<Vec<_>>()
        .join(" · ");
    let wo = [p.ort.as_str(), p.nummern.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let mut h = format!("<li><button class=\"zeile\" data-act=\"oeffnen\" data-id=\"{}\"><strong>{}</strong> {marke}", esc(&p.id), esc(&p.name));
    for t in [wo, letzte] {
        if !t.is_empty() {
            h.push_str(&format!("<span class=\"meta\">{}</span>", esc(&t)));
        }
    }
    h.push_str("</button></li>");
    h
}

fn foto_moeglich(a: &App) -> bool {
    a.rundgang.as_ref().is_some_and(|r| r.arten.iter().any(|x| x.code == a.eingabe.art && x.foto))
}

fn punkt_html(a: &App, p: &Punkt) -> String {
    let e = &a.eingabe;
    let mut h = format!("<p><button class=\"ghost\" data-act=\"liste\">‹ Alle Zähler</button></p><h2>{}</h2><dl class=\"angaben\">", esc(&p.name));
    for (k, v) in [
        ("Nummer", &p.nummern),
        ("Gerät", &p.geraet),
        ("Messpunkt", &p.id),
        ("Sparte", &p.sparte),
        ("Ort", &p.ort),
        ("Weg", &p.weg),
        ("Zugang", &p.zugang),
        ("Kontakt", &p.kontakt),
    ] {
        if !v.is_empty() {
            h.push_str(&format!("<dt>{k}</dt><dd>{}</dd>", esc(v)));
        }
    }
    h.push_str("</dl>");
    if let Some(x) = a.eigene.iter().find(|x| x.geraet == p.geraet) {
        let t = match logic::zustand(x, Some(p), &a.ausgang) {
            Zustand::Wartet => "wartet auf Verbindung und geht dann von selbst raus".to_string(),
            Zustand::Abgewiesen => format!("abgewiesen: {}", a.ausgang.iter().find(|o| o.id == x.msg).map(|o| o.fehler.as_str()).unwrap_or_default()),
            Zustand::Gesendet => "gesendet, von der Verwaltung noch nicht übernommen".into(),
            Zustand::Uebernommen => "von der Verwaltung übernommen".into(),
        };
        let f = match x.fotos {
            0 => String::new(),
            1 => " mit Foto".into(),
            n => format!(" mit {n} Fotos"),
        };
        h.push_str(&format!("<p class=\"hinweis\">Ablesung vom {}{f}: {}</p>", logic::datum_de(&x.datum), esc(&t)));
    }
    h.push_str("<div class=\"anmerkung\">");
    for (i, z) in p.zaehlwerke.iter().enumerate() {
        let letzte = logic::staende(p, z, &a.eigene, &a.ausgang)
            .iter()
            .take(2)
            .map(|s| format!("{}: {}", logic::datum_de(&s.am), logic::zahl_de(s.stand, z.stellen)))
            .collect::<Vec<_>>()
            .join(" · ");
        h.push_str(&format!(
            "<label>{}<span class=\"stand\"><input name=\"stand{i}\" inputmode=\"decimal\" autocomplete=\"off\" value=\"{}\"><span>{}</span></span><span class=\"meta\">{}</span></label>",
            esc(if p.zaehlwerke.len() == 1 { "Zählerstand" } else { &z.name }),
            esc(e.werte.get(&z.code).map(String::as_str).unwrap_or_default()),
            esc(&z.einheit),
            esc(&if letzte.is_empty() { "noch kein Stand".to_string() } else { format!("zuletzt {letzte}") })
        ));
    }
    if foto_moeglich(a) {
        h.push_str(
            "<p class=\"fototitel\">Fotos zum Nachweis<span class=\"meta\">Zählernummer und Stand gut lesbar; sie liegen danach bei der Ablesung</span></p><div class=\"dateiwahl\"><label class=\"button\">Foto aufnehmen<input type=\"file\" accept=\"image/*\" capture=\"environment\" data-act=\"dateien\" hidden></label>\
             <label class=\"button\">Bild auswählen<input type=\"file\" accept=\"image/*\" multiple data-act=\"dateien\" hidden></label></div>",
        );
        if !e.fotos.is_empty() {
            h.push_str("<ul class=\"fotos\">");
            for (i, f) in e.fotos.iter().enumerate() {
                h.push_str(&format!("<li><img alt=\"Foto {}\" src=\"{}\"><span class=\"meta\">{}</span><button class=\"ghost\" data-act=\"weg\" data-i=\"{i}\" aria-label=\"Foto nicht senden\">✕</button></li>", i + 1, esc(&f.vorschau), logic::zeit_de(&f.aufgenommen)));
            }
            h.push_str("</ul>");
        }
    }
    h.push_str(&format!("<div class=\"paar\"><label>Abgelesen am<input type=\"date\" name=\"datum\" max=\"{}\" value=\"{}\"></label><label>Art<select name=\"art\">", heute(), esc(&e.datum)));
    for x in a.rundgang.iter().flat_map(|r| &r.arten) {
        h.push_str(&format!("<option value=\"{}\"{}>{}</option>", esc(&x.code), if x.code == e.art { " selected" } else { "" }, esc(&x.name)));
    }
    h.push_str(&format!("</select></label></div><label>Bemerkung (freiwillig)<textarea name=\"bemerkung\" rows=\"2\">{}</textarea></label>", esc(&e.bemerkung)));
    let aus = if a.beschaeftigt { " disabled" } else { "" };
    if e.fragen.is_empty() {
        h.push_str(&format!("<p><button class=\"primary\" data-act=\"senden\"{aus}>Ablesung senden</button></p>"));
    } else {
        h.push_str("<div class=\"nachfrage\" role=\"alert\"><p><strong>Stimmt das?</strong></p><ul>");
        for f in &e.fragen {
            h.push_str(&format!("<li>{}</li>", esc(f)));
        }
        h.push_str(&format!(
            "</ul><p class=\"knoepfe\"><button class=\"primary\" data-act=\"trotzdem\"{aus}>Ja, so senden</button> <button class=\"ghost\" data-act=\"aendern\">Noch einmal ablesen</button></p></div>"
        ));
    }
    h.push_str("</div>");
    h
}
