//! Ausdruck des Protokolls als HTML: in der App angezeigt und gedruckt oder als eigene Datei
//! gespeichert und im Browser geöffnet. Alles kommt vom Gerät, es braucht kein Netz.

use crate::logic::{datum_de, zahl_de, Protokoll, Stand, Zeile};

/// Gestaltung; gilt nur innerhalb von `.druck`, dazu die Seite selbst.
pub const CSS: &str = "\
@page { size: A4; margin: 14mm 14mm 16mm; @bottom-right { content: counter(page) ' / ' counter(pages); font: 8pt sans-serif; color: #000; } }\
.druck { color-scheme: light; background: #fff; color: #000; font: 10pt/1.35 sans-serif; max-width: 182mm; margin: 0 auto; overflow-wrap: anywhere; }\
.druck h1 { font-size: 14pt; margin: 0 0 3mm; } .druck h2 { font-size: 11.5pt; margin: 5mm 0 1.5mm; break-after: avoid; }\
.druck p { margin: 0 0 2mm; } .druck table + p { margin-top: 3mm; } .druck .vor { white-space: pre-line; } .druck small { font-size: 8pt; }\
.druck table { width: 100%; border-collapse: collapse; } .druck thead { display: table-header-group; }\
.druck th, .druck td { text-align: left; vertical-align: top; padding: 1mm 2mm 1mm 0; border-bottom: 0.2mm solid #999; font-size: 9.5pt; }\
.druck th { border-bottom: 0.4mm solid #000; } .druck tr { break-inside: avoid; } .druck .z { text-align: right; padding-right: 0; }\
.druck .kopf td { border: none; padding: 0.3mm 4mm 0.3mm 0; } .druck .kopf td:first-child { width: 26mm; }\
.druck .raum td { font-weight: bold; border-bottom: none; padding-top: 2mm; break-after: avoid; }\
.druck .ende { break-inside: avoid; margin-top: 5mm; } .druck .namen { display: flex; flex-wrap: wrap; gap: 0 10mm; }\
.druck .namen div { flex: 0 0 80mm; margin-top: 17mm; border-top: 0.3mm solid #000; padding-top: 1mm; font-size: 9pt; }\
.druck .fassung { margin-top: 5mm; font-size: 8pt; }";

/// Eigenständige Datei.
pub fn datei(p: &Protokoll, s: &Stand, fassung: &str) -> String {
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{} {}</title><style>body{{margin:4mm}}@media print{{body{{margin:0}}}}{CSS}</style></head><body>{}</body></html>",
        esc(&p.id),
        esc(&p.titel),
        blatt(p, s, fassung)
    )
}

/// Das Protokoll; fassung = Zeitpunkt der Erfassung als Text, leer = keine Angabe.
pub fn blatt(p: &Protokoll, s: &Stand, fassung: &str) -> String {
    let mut h = format!("<article class=\"druck\"><h1>{}</h1><table class=\"kopf\">", esc(&p.titel));
    let datum = datum_de(&p.datum);
    let fest = [("Protokoll", p.id.as_str()), ("Datum", datum.as_str())];
    for (a, b) in fest.into_iter().chain(p.kopf.iter().map(|k| (k.0.as_str(), k.1.as_str()))) {
        h.push_str(&format!("<tr><td>{}</td><td>{}</td></tr>", esc(a), esc(b)));
    }
    h.push_str("</table>");
    if !p.teilnehmer.is_empty() {
        h.push_str("<h2>Beteiligte</h2><table><tbody>");
        for t in &p.teilnehmer {
            let name = if t.hinweis.is_empty() { t.name.clone() } else { format!("{}, {}", t.name, t.hinweis) };
            h.push_str(&format!("<tr><td>{}</td><td>{}</td><td class=\"z\">{}</td></tr>", esc(&t.rolle), esc(&name), if t.anwesend { "anwesend" } else { "nicht anwesend" }));
        }
        h.push_str("</tbody></table>");
    }
    absatz(&mut h, &p.einleitung);
    if !p.zeilen.is_empty() {
        h.push_str("<h2>Zustand der Räume</h2><table><thead><tr><th style=\"width:50%\">Bauteil</th><th style=\"width:18%\">Zustand</th><th>Feststellung</th></tr></thead><tbody>");
        let mut raum = None;
        for g in gruppen(&p.zeilen) {
            if raum != Some(&g[0].raum) {
                raum = Some(&g[0].raum);
                h.push_str(&format!("<tr class=\"raum\"><td colspan=\"3\">{}</td></tr>", esc(&g[0].raum)));
            }
            let z = g[0];
            let zustand = s.zustaende.iter().find(|x| x.code == z.zustand).map(|x| x.name.as_str()).unwrap_or(&z.zustand);
            h.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                g.iter().map(|z| bauteil(z)).collect::<Vec<_>>().join(", "),
                if zustand.is_empty() { "ohne Angabe".into() } else { esc(zustand) },
                mit_fotos(&z.bemerkung, &z.fotos)
            ));
        }
        h.push_str("</tbody></table>");
    }
    h.push_str("<h2>Mängel</h2>");
    let maengel: Vec<_> = p.maengel.iter().filter(|m| !m.text.trim().is_empty()).collect();
    if maengel.is_empty() {
        h.push_str("<p>Keine Mängel festgehalten.</p>");
    } else {
        h.push_str("<table><thead><tr><th>Nr.</th><th style=\"width:22%\">Raum / Bauteil</th><th>Mangel</th><th style=\"width:18%\">Verantwortung</th><th>Frist</th></tr></thead><tbody>");
        for (i, m) in maengel.iter().enumerate() {
            let v = s.verantwortung.iter().find(|v| v.code == m.verantwortung).map(|v| v.name.as_str()).unwrap_or(&m.verantwortung);
            h.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", i + 1, esc(&m.ort()), mit_fotos(&m.text, &m.fotos), esc(v), datum_de(&m.frist)));
        }
        h.push_str("</tbody></table>");
    }
    if !p.zaehler.is_empty() {
        h.push_str("<h2>Zählerstände</h2><table><thead><tr><th>Zähler</th><th>Nummer</th><th class=\"z\">letzter Stand</th><th class=\"z\">Stand</th></tr></thead><tbody>");
        for z in &p.zaehler {
            let letzter = z.letzter.map(|l| format!("{} <small>({})</small>", zahl_de(l), datum_de(&z.letzter_am))).unwrap_or_default();
            let stand = z.stand.map(|v| format!("<b>{}</b> {}", zahl_de(v), esc(&z.einheit))).unwrap_or_else(|| if z.bemerkung.is_empty() { "nicht abgelesen".into() } else { String::new() });
            let zusatz = mit_fotos(&z.bemerkung, &z.fotos);
            let trenner = if stand.is_empty() || zusatz.is_empty() { "" } else { "<br>" };
            h.push_str(&format!("<tr><td>{}</td><td>{}</td><td class=\"z\">{letzter}</td><td class=\"z\">{stand}{trenner}{zusatz}</td></tr>", esc(&z.name), esc(&z.nummer_text())));
        }
        h.push_str("</tbody></table>");
    }
    if !p.pruefpunkte.is_empty() {
        h.push_str("<h2>Schlüssel und Prüfliste</h2><table><tbody>");
        for c in &p.pruefpunkte {
            let wert = if c.wert.trim().is_empty() { "ohne Angabe" } else { c.wert.as_str() };
            h.push_str(&format!("<tr><td style=\"width:45%\">{}</td><td class=\"vor\">{}{}</td></tr>", esc(&c.name), esc(wert), if c.bemerkung.is_empty() { String::new() } else { format!(" – {}", esc(&c.bemerkung)) }));
        }
        h.push_str("</tbody></table>");
    }
    if !p.bemerkungen.trim().is_empty() {
        h.push_str("<h2>Bemerkungen und Vereinbarungen</h2>");
        absatz(&mut h, &p.bemerkungen);
    }
    h.push_str("<div class=\"ende\">");
    absatz(&mut h, &p.schluss);
    h.push_str(&format!("<p>{}, den {datum}</p><div class=\"namen\">", if p.ort.is_empty() { "____________________".into() } else { esc(&p.ort) }));
    for t in p.teilnehmer.iter().filter(|t| t.unterschreibt) {
        h.push_str(&format!("<div>{} ({})</div>", esc(&t.name), esc(&t.rolle)));
    }
    h.push_str("</div>");
    if !fassung.is_empty() {
        h.push_str(&format!("<p class=\"fassung\">{}, Fassung vom {}</p>", esc(&p.id), esc(fassung)));
    }
    h + "</div></article>"
}

/// Aufeinanderfolgende Bauteile eines Raums mit gleichem Zustand und ohne Feststellung stehen in
/// einer Zeile – das spart vor Ort Papier.
fn gruppen(zeilen: &[Zeile]) -> Vec<Vec<&Zeile>> {
    let einfach = |z: &Zeile| z.bemerkung.trim().is_empty() && z.fotos.is_empty();
    let mut out: Vec<Vec<&Zeile>> = Vec::new();
    for z in zeilen {
        match out.last_mut() {
            Some(g) if g[0].raum == z.raum && g[0].zustand == z.zustand && einfach(g[0]) && einfach(z) => g.push(z),
            _ => out.push(vec![z]),
        }
    }
    out
}

fn bauteil(z: &Zeile) -> String {
    let name = if z.bauteil.is_empty() { "Raum allgemein" } else { &z.bauteil };
    if z.beschreibung.is_empty() {
        esc(name)
    } else {
        format!("{} <small>({})</small>", esc(name), esc(&z.beschreibung))
    }
}

fn mit_fotos(text: &str, fotos: &[i64]) -> String {
    let f = match fotos {
        [] => String::new(),
        l => format!("<small>(Foto {})</small>", l.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")),
    };
    [esc(text.trim()), f].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn absatz(h: &mut String, text: &str) {
    if !text.trim().is_empty() {
        h.push_str(&format!("<p class=\"vor\">{}</p>", esc(text.trim())));
    }
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Mangel, Teilnehmer, Zaehler, Zustand};

    #[test]
    fn protokoll_als_html() {
        let z = |zeile, raum: &str, bauteil: &str, zustand: &str, bemerkung: &str| Zeile { zeile, raum: raum.into(), bauteil: bauteil.into(), zustand: zustand.into(), bemerkung: bemerkung.into(), ..Default::default() };
        let s = Stand { zustaende: vec![Zustand { code: "OK".into(), name: "in Ordnung".into(), ..Default::default() }], ..Default::default() };
        let p = Protokoll {
            id: "UA-1".into(),
            titel: "Auszug <Pohl>".into(),
            datum: "2027-01-29".into(),
            kopf: vec![("Mietobjekt".into(), "W2908".into())],
            zeilen: vec![z(1, "Flur", "Boden", "OK", ""), z(2, "Flur", "Decke", "OK", ""), z(3, "Flur", "Wände", "OK", "Kratzer"), z(4, "Bad", "Boden", "OK", ""), z(5, "Bad", "Decke", "", "")],
            maengel: vec![Mangel { raum: "Flur".into(), text: "Loch".into(), intern: "GEHEIM".into(), frist: "2027-02-12".into(), fotos: vec![3], ..Default::default() }, Mangel::default()],
            zaehler: vec![Zaehler { name: "HKV".into(), stand: Some(12.5), ..Default::default() }, Zaehler { name: "KW".into(), bemerkung: "nicht zugänglich".into(), ..Default::default() }],
            teilnehmer: vec![Teilnehmer { name: "Pohl".into(), rolle: "Mieter".into(), unterschreibt: true, ..Default::default() }, Teilnehmer { name: "Zeuge".into(), rolle: "Zeuge".into(), ..Default::default() }],
            ..Default::default()
        };
        let h = datei(&p, &s, "29.01.2027 10:15");
        assert!(h.starts_with("<!doctype html>") && h.contains("Auszug &lt;Pohl&gt;") && h.contains("Fassung vom 29.01.2027 10:15"));
        assert!(h.contains("<td>Boden, Decke</td><td>in Ordnung</td><td></td>") && h.contains("<td>Wände</td><td>in Ordnung</td><td>Kratzer</td>"));
        assert!(h.contains("<td>Decke</td><td>ohne Angabe</td>"));
        assert!(h.contains("Loch <small>(Foto 3)</small>") && h.contains("12.02.2027") && !h.contains("<td>2</td>"));
        assert!(h.contains("<b>12,5</b>") && h.contains("nicht zugänglich"));
        assert!(!h.contains("GEHEIM"), "interne Bemerkung im Ausdruck");
        assert!(h.contains("<div>Pohl (Mieter)</div>") && !h.contains("<div>Zeuge"));
    }
}
