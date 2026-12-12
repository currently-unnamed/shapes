//! The title screen — up until a key is pressed.
//!
//! Modelled on vim's own startup: a small logo, the name and version, what it is, a rule, one line to
//! press a key, and a rule. The logo is a three-element diagram in the layer colours, fading into the
//! dark as it runs right, as if the rest of the architecture were off the edge of the screen.

use super::theme;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Paragraph};

pub struct Splash;

/// A colour on its way into the ground: `t` of 0 is the colour, 1 is the ground itself. Into
/// the ground and not into black — the screen is only black in one theme, and fading to it
/// anywhere else leaves a dark smear where the logo should thin out.
fn fade(c: Color, t: f32) -> Color {
    let rgb = |c: Color| if let Color::Rgb(r, g, b) = c { (r as f32, g as f32, b as f32) } else { (128.0, 128.0, 128.0) };
    let ((r, g, b), (gr, gg, gb)) = (rgb(c), rgb(theme::t().ground));
    let t = t.clamp(0.0, 1.0);
    let mix = |from: f32, to: f32| (from + (to - from) * t) as u8;
    Color::Rgb(mix(r, gr), mix(g, gg), mix(b, gb))
}

/// What the app is, in a line, under its name.
const TAGLINE: &str = "A diagramming ontology for enterprise architecture";

const LOGO: [&str; 5] = [
    "╭────────╮        ╭────────╮",
    "│  api   │ ─────▷ │ service │",
    "╰────────╯        ╰───┬────╯",
    "                 ╭────┴─────╮",
    "                 │  topic   │",
];

impl Widget for Splash {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // One ground under every cell, drawn or empty. A drawn cell once sat on `inverse` —
        // the colour of text on an accent, black in the dark theme — which showed as black
        // blocks behind the logo and the words wherever the ground is not black.
        let bg = Style::new().bg(theme::t().ground);
        Block::default().style(bg).render(area, buf);
        let colours = [theme::t().orange, theme::t().orange, theme::t().orange, theme::t().aqua, theme::t().aqua];
        let logo_w = LOGO.iter().map(|r| r.chars().count()).max().unwrap_or(1) as u16;
        let span = (logo_w.max(2) - 1) as f32;
        let logo: Vec<Line> = LOGO
            .iter()
            .enumerate()
            .map(|(r, row)| {
                Line::from(
                    row.chars()
                        .enumerate()
                        .map(|(c, ch)| {
                            if ch == ' ' {
                                Span::styled(" ", bg)
                            } else {
                                Span::styled(ch.to_string(), Style::new().fg(fade(colours[r], c as f32 / span)).bg(theme::t().ground))
                            }
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        // As wide as the line it sits under, so the rules frame the words and are not
        // shorter than them.
        const RULE_W: usize = TAGLINE.len();
        let rule = || Line::styled("─".repeat(RULE_W), Style::new().fg(theme::t().grid).bg(theme::t().ground));
        let text: Vec<Line> = vec![
            Line::styled("", bg),
            Line::from(vec![
                Span::styled(":", Style::new().fg(theme::t().grid).bg(theme::t().ground)),
                Span::styled("shapes", Style::new().fg(theme::t().green).bg(theme::t().ground).bold()),
                Span::styled(concat!("  v", env!("CARGO_PKG_VERSION")), Style::new().fg(theme::t().dim).bg(theme::t().ground)),
            ]),
            Line::styled(TAGLINE, Style::new().fg(theme::t().muted).bg(theme::t().ground)),
            rule(),
            Line::styled("press any key to continue", Style::new().fg(theme::t().dim).bg(theme::t().ground)),
            rule(),
        ];
        let total = LOGO.len() as u16 + text.len() as u16;
        let top = area.y + area.height.saturating_sub(total) / 2;
        let logo_rect = Rect {
            x: area.x + area.width.saturating_sub(logo_w) / 2,
            y: top,
            width: logo_w.min(area.width),
            height: (LOGO.len() as u16).min(area.height),
        };
        Paragraph::new(logo).render(logo_rect, buf);
        let text_rect = Rect {
            y: top + LOGO.len() as u16,
            height: (text.len() as u16).min(area.height.saturating_sub(LOGO.len() as u16)),
            ..area
        };
        Paragraph::new(text).alignment(Alignment::Center).render(text_rect, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn the_splash_shows_the_logo_name_and_tagline() {
        let mut term = Terminal::new(TestBackend::new(70, 20)).unwrap();
        term.draw(|f| f.render_widget(Splash, f.area())).unwrap();
        let text: String = term.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains("api") && text.contains("topic"));
        assert!(text.contains(":shapes"));
        let rows: Vec<String> = term.backend().buffer().content.chunks(70).map(|r| r.iter().map(|c| c.symbol()).collect()).collect();
        let name = rows.iter().position(|r| r.contains(":shapes")).unwrap();
        assert_eq!(rows[name + 1].trim(), "A diagramming ontology for enterprise architecture", "what it is, under its name and version");
        assert!(text.contains("press any key to continue"));
        assert!(!text.contains("driven like vim"), "no tagline on the title screen");
        // One ground, under what is drawn as much as under what is not.
        let ground = theme::t().ground;
        assert!(term.backend().buffer().content.iter().all(|c| c.bg == ground), "no cell sits on a ground of its own");
    }
}
