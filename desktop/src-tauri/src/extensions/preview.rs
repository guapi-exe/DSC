use super::DeviceCard;
use crate::{
    dashboard::Board,
    lua,
    model::{self, AppState, CardScene, InstalledCard, Object, Result, SceneNode},
    store,
};
use std::fmt::Write;
pub(super) fn xml(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\r' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}
pub(super) fn card_scene(
    card: &DeviceCard,
    theme: &str,
    width: u32,
    height: u32,
    surface: Option<&str>,
) -> Result<CardScene> {
    let mut app = AppState::default();
    app.demo_mode = true;
    app.settings.theme = theme.into();
    app.settings.time_zone = "UTC".into();
    app.settings.active_card_id = card.manifest.id.clone();
    app.data.demo = Some(true);
    app.data.usage.source = "dsc-synthetic-preview".into();
    app.data.usage.freshness = "current".into();
    app.data.usage.requests = 12;
    app.data.usage.input_tokens = 2000;
    app.data.usage.output_tokens = 400;
    app.data.usage.cache_read_tokens = 600;
    app.data.usage.total_tokens = 3000;
    app.data.usage.cost_usd = None;
    app.data.system.cpu_percent = Some(18.0);
    app.data.system.memory_used_mb = Some(128.0);
    app.data.system.memory_total_mb = Some(512.0);
    app.data.system.uptime_seconds = Some(3600);
    app.data.audio.available = true;
    app.data.audio.rms = 0.2;
    app.data.audio.peak = 0.4;
    app.data.audio.bands = vec![0.1, 0.3, 0.5, 0.35, 0.2];
    app.data.audio.source = "synthetic-preview".into();
    let installed = InstalledCard {
        manifest: card.manifest.clone(),
        enabled: true,
        builtin: false,
        settings: store::merge_defaults(&card.manifest, &Object::new()),
        source: None,
        last_error: None,
    };
    let mut context = model::card_context(&app, &installed, Object::new(), width, height);
    if let Some(s) = surface { context["surface"] = serde_json::json!(s); }
    if card.manifest.permissions.iter().any(|p| p == "clock") {
        context["now"] = serde_json::json!("2026-01-01T12:00:00+00:00");
        context["epochSeconds"] = serde_json::json!(1767268800u64);
    }
    lua::render(&crate::card_modules::bundle(&card.source, &card.modules)?, context, None).map(|(scene, _)| scene)
}
fn svg_start(width: u32, height: u32, background: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img"><title>DSC synthetic sample preview</title><desc>Sample data only. No private records or device controls are read.</desc><rect width="{width}" height="{height}" fill="{background}"/>"#
    )
}
fn heatmap_svg(svg: &mut String, node: &SceneNode, w: f64, h: f64) {
    let values = node.values.as_deref().unwrap_or(&[]);
    let count = values.len().min(366);
    if count == 0 || h <= 0. {
        return;
    }
    let offset = node.start_weekday.unwrap_or(0).min(6) as usize;
    let gap = node
        .cell_gap
        .filter(|gap| gap.is_finite())
        .unwrap_or(2.)
        .clamp(0., 32.);
    let columns = (offset + count).div_ceil(7);
    let dx = (w + gap) / columns as f64;
    let dy = (h + gap) / 7.;
    let cell = (dx.min(dy) - gap).floor().max(1.);
    let radius = if cell > 6. { 2. } else { 0. };
    let color = xml(node.color.as_deref().unwrap_or("#E5E7EB"));
    let fallback = ["#2D3035", "#2F4A60", "#426C89", "#699AB7", "#9DCEE8"];
    for (i, value) in values.iter().take(count).enumerate() {
        let index = offset + i;
        let x = node.x + ((index / 7) as f64 * dx).round();
        let y = node.y + ((index % 7) as f64 * dy).round();
        if *value == -2. {
            let _ = write!(
                svg,
                r#"<circle cx="{}" cy="{}" r="{}" fill="{color}" opacity="0.5"/>"#,
                x + cell / 2.,
                y + cell / 2.,
                if cell > 6. { 1. } else { 0.5 }
            );
        } else if *value < 0. || !value.is_finite() {
            let _ = write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{cell}" height="{cell}" rx="{radius}" fill="none" stroke="{color}" opacity="0.5"/>"#
            );
        } else {
            let level = if *value > 0. {
                (value.clamp(0., 1.) * 4.).ceil() as usize
            } else {
                0
            };
            let fill = xml(node
                .palette
                .as_ref()
                .and_then(|palette| palette.get(level))
                .map(String::as_str)
                .unwrap_or(fallback[level]));
            let _ = write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{cell}" height="{cell}" rx="{radius}" fill="{fill}"/>"#
            );
        }
    }
}
fn usage_chart_svg(svg: &mut String, node: &SceneNode, w: f64, h: f64) {
    let groups = node.series.as_deref().unwrap_or(&[]);
    let groups = &groups[..groups.len().min(6)];
    let count = groups
        .first()
        .map(|group| group.values.len().min(366))
        .unwrap_or(0);
    if count == 0 || h <= 0. {
        return;
    }
    let known = |value: f64| {
        if value.is_finite() && value >= 0. {
            Some(value.clamp(0., 1.))
        } else {
            None
        }
    };
    if node.variant.as_deref() == Some("candles") {
        let bucket = node.bucket_size.unwrap_or(1).clamp(1, 366) as usize;
        let total = count.div_ceil(bucket);
        let step = w / total as f64;
        let part = step / groups.len() as f64;
        let body_width = (part * 0.65).floor().max(1.);
        let scale = (h - 1.).max(0.);
        for (k, group) in groups.iter().enumerate() {
            let color = xml(&group.color);
            let _ = write!(
                svg,
                r#"<g fill="{color}" stroke="{color}"><title>{}</title>"#,
                xml(&group.label)
            );
            for b in 0..total {
                // Anchor buckets to the latest day. Missing days are skipped;
                // observed zero is a valid open, close, high or low.
                let end = count - (total - 1 - b) * bucket;
                let start = end.saturating_sub(bucket);
                let mut values = group
                    .values
                    .iter()
                    .take(end)
                    .skip(start)
                    .copied()
                    .filter_map(known);
                let Some(open) = values.next() else { continue };
                let (mut close, mut high, mut low) = (open, open, open);
                for value in values {
                    close = value;
                    high = high.max(value);
                    low = low.min(value);
                }
                let x = node.x + b as f64 * step + (k as f64 + 0.5) * part;
                let top = node.y + scale - open.max(close) * scale;
                let bottom = node.y + scale - open.min(close) * scale;
                let _ = write!(
                    svg,
                    r#"<line x1="{x}" x2="{x}" y1="{}" y2="{}"/><rect x="{}" y="{top}" width="{body_width}" height="{}" stroke="none" opacity="{}"/>"#,
                    node.y + scale - high * scale,
                    node.y + scale - low * scale,
                    x - body_width / 2.,
                    (bottom - top).max(1.),
                    if close < open { 2. / 3. } else { 1. }
                );
            }
            svg.push_str("</g>");
        }
    } else {
        let step = w / count as f64;
        let width = (step.ceil() - 1.).max(1.);
        let mut sums = vec![0.0_f64; count];
        for group in groups {
            let color = xml(&group.color);
            let _ = write!(
                svg,
                r#"<g fill="{color}"><title>{}</title>"#,
                xml(&group.label)
            );
            for (i, sum) in sums.iter_mut().enumerate() {
                let Some(value) = group.values.get(i).copied().and_then(known) else {
                    continue;
                };
                let bottom = node.y + h - (*sum).min(1.) * h;
                *sum += value;
                let top = node.y + h - (*sum).min(1.) * h;
                if bottom > top {
                    let _ = write!(
                        svg,
                        r#"<rect x="{}" y="{top}" width="{width}" height="{}"/>"#,
                        node.x + (i as f64 * step).floor(),
                        bottom - top
                    );
                }
            }
            svg.push_str("</g>");
        }
    }
}
pub(super) fn scene_svg(scene: &CardScene) -> String {
    let mut svg = svg_start(scene.width, scene.height, &scene.background);
    for (index, n) in scene.nodes.iter().enumerate() {
        let x = n.x;
        let y = n.y;
        let w = n.width.unwrap_or(scene.width as f64 - x).max(1.0);
        let h = n.height.unwrap_or(40.).max(0.0);
        let color = n.color.as_deref().unwrap_or("#E5E7EB");
        let opacity = n.opacity.unwrap_or(1.);
        let radius = n.radius.unwrap_or(0.);
        let _ = write!(svg, "<g opacity=\"{opacity}\">");
        match n.kind.as_str() {
            "heatmap" | "usage-chart" => {
                let _ = write!(
                    svg,
                    r#"<defs><clipPath id="plot{index}"><rect x="{x}" y="{y}" width="{w}" height="{h}"/></clipPath></defs><g clip-path="url(#plot{index})">"#
                );
                if n.kind == "heatmap" {
                    heatmap_svg(&mut svg, n, w, h);
                } else {
                    usage_chart_svg(&mut svg, n, w, h);
                }
                svg.push_str("</g>");
            }
            "rect" => {
                let _ = write!(
                    svg,
                    r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" fill="{color}"/>"#
                );
            }
            "line" => {
                let _ = write!(
                    svg,
                    r#"<line x1="{x}" y1="{y}" x2="{}" y2="{}" stroke="{color}" stroke-width="{}"/>"#,
                    x + w,
                    y + h,
                    n.stroke_width.unwrap_or(2.)
                );
            }
            "text" => {
                let font = n.font_size.unwrap_or(20.);
                let (anchor, tx) = match n.align.as_deref() {
                    Some("center") => ("middle", x + w / 2.),
                    Some("right") => ("end", x + w),
                    _ => ("start", x),
                };
                let _ = write!(
                    svg,
                    r#"<defs><clipPath id="text{index}"><rect x="{x}" y="{y}" width="{w}" height="{h}"/></clipPath></defs><text fill="{color}" font-size="{font}" font-family="Segoe UI, Microsoft YaHei UI, sans-serif" text-anchor="{anchor}" dominant-baseline="text-before-edge" clip-path="url(#text{index})">"#
                );
                for (row, line) in n.text.as_deref().unwrap_or("").lines().take(32).enumerate() {
                    let _ = write!(
                        svg,
                        "<tspan x=\"{tx}\" y=\"{}\">{}</tspan>",
                        y + row as f64 * font * 1.2,
                        xml(line)
                    );
                }
                svg.push_str("</text>");
            }
            "progress" => {
                let bg = n.background.as_deref().unwrap_or("#263244");
                let _ = write!(
                    svg,
                    r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" fill="{bg}"/><rect x="{x}" y="{y}" width="{}" height="{h}" rx="{radius}" fill="{color}"/>"#,
                    w * n.value.unwrap_or(0.).clamp(0., 1.)
                );
            }
            "sparkline" | "bars" => {
                let values = n.values.as_deref().unwrap_or(&[]);
                if !values.is_empty() {
                    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
                    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    if n.kind == "sparkline" && values.len() > 1 {
                        let points = values
                            .iter()
                            .enumerate()
                            .map(|(i, v)| {
                                format!(
                                    "{},{}",
                                    x + i as f64 * w / (values.len() - 1) as f64,
                                    y + h
                                        - if max == min {
                                            h / 2.
                                        } else {
                                            (v - min) / (max - min) * h
                                        }
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        let _ = write!(
                            svg,
                            r#"<polyline points="{points}" fill="none" stroke="{color}" stroke-width="{}"/>"#,
                            n.stroke_width.unwrap_or(2.)
                        );
                    } else if n.kind == "bars" {
                        let step = w / values.len() as f64;
                        for (i, value) in values.iter().enumerate() {
                            let height = (value.max(0.) / max.max(1.)) * h;
                            let _ = write!(
                                svg,
                                r#"<rect x="{}" y="{}" width="{}" height="{height}" fill="{color}"/>"#,
                                x + i as f64 * step,
                                y + h - height,
                                (step - 2.).max(1.)
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    svg
}
pub(super) fn page_svg(page: &Board, theme: &str, width: u32, height: u32) -> String {
    let dark = theme == "dark";
    let bg = if dark { "#171A20" } else { "#F5F6F8" };
    let panel = if dark { "#232833" } else { "#FFFFFF" };
    let text = if dark { "#E8ECF4" } else { "#202838" };
    let muted = if dark { "#ACB8CC" } else { "#566278" };
    let accent = if dark { "#8CB7F0" } else { "#315E9F" };
    let mut svg = svg_start(width, height, bg);
    let _ = write!(
        svg,
        r#"<text x="20" y="28" font-family="Segoe UI, Microsoft YaHei UI, sans-serif" font-size="18" fill="{text}">{}</text><text x="20" y="48" font-size="11" fill="{muted}">SYNTHETIC SAMPLE — not live device or account data</text>"#,
        xml(&page.name)
    );
    let rows = page
        .widgets
        .iter()
        .map(|w| w.layout.y + w.layout.h)
        .max()
        .unwrap_or(4)
        .max(1) as f64;
    let cw = (width as f64 - 40.).max(12.) / 12.;
    let ch = (height as f64 - 76.).max(rows) / rows;
    for (index, w) in page.widgets.iter().enumerate() {
        let x = 20. + w.layout.x as f64 * cw;
        let y = 62. + w.layout.y as f64 * ch;
        let width = (w.layout.w as f64 * cw - 8.).max(1.);
        let height = (w.layout.h as f64 * ch - 8.).max(1.);
        let _ = write!(
            svg,
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="8" fill="{panel}"/><defs><clipPath id="widget{index}"><rect x="{x}" y="{y}" width="{width}" height="{height}"/></clipPath></defs><g clip-path="url(#widget{index})" font-family="Segoe UI, Microsoft YaHei UI, sans-serif"><text x="{}" y="{}" font-size="12" fill="{muted}">{}</text>"#,
            x + 12.,
            y + 20.,
            xml(&w.title)
        );
        let value = match w.kind.as_str() {
            "text" => w.options.text.as_deref().unwrap_or(""),
            "clock" => "12:00",
            "audio" => "Sample 20%",
            _ => match w.binding.metric.as_deref() {
                Some("totalTokens") => "3,000",
                Some("inputTokens") => "2,000",
                Some("outputTokens") => "400",
                Some("cacheReadTokens") => "600",
                Some("cacheWriteTokens") => "0",
                Some("requests") => "12",
                Some("costUsd") => "—",
                Some("cpuPercent") => "18%",
                _ => "Sample",
            },
        };
        if w.kind == "trend" {
            let points = (0..6)
                .map(|i| {
                    format!(
                        "{},{}",
                        x + 12. + i as f64 * (width - 24.).max(1.) / 5.,
                        y + height
                            - 12.
                            - [0.2, 0.45, 0.3, 0.65, 0.5, 0.8][i] * (height - 48.).max(1.)
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            let _ = write!(
                svg,
                r#"<polyline points="{points}" fill="none" stroke="{accent}" stroke-width="2"/>"#
            );
        } else {
            let value: String = value.chars().take(200).collect();
            let _ = write!(
                svg,
                r#"<text x="{}" y="{}" font-size="{}" fill="{text}">{}</text>"#,
                x + 12.,
                y + 48.,
                if w.kind == "metric" || w.kind == "clock" {
                    24
                } else {
                    13
                },
                xml(&value)
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    svg
}

#[cfg(test)]
mod dense_plot_tests {
    use super::*;
    use serde_json::{json, Value};

    fn svg(node: Value) -> String {
        let scene: CardScene = serde_json::from_value(json!({
            "width":800,"height":480,"background":"#101010","nodes":[node]
        }))
        .unwrap();
        lua::validate_scene(&scene).unwrap();
        scene_svg(&scene)
    }

    #[test]
    fn heatmap_svg_draws_palette_unknown_outline_and_future_dot() {
        let output = svg(
            json!({"id":"year","type":"heatmap","x":10,"y":20,"width":100,"height":70,
            "startWeekday":6,"cellGap":2,"color":"#50545B",
            "palette":["#111111","#222222","#333333","#444444","#555555"],
            "values":[0,0.25,-1,-2,1]}),
        );
        assert!(output
            .contains(r##"<rect x="10" y="82" width="8" height="8" rx="2" fill="#111111"/>"##));
        assert!(output.contains(r##"fill="#222222""##));
        assert!(output.contains(r##"fill="#555555""##));
        assert_eq!(
            output
                .matches(r##"fill="none" stroke="#50545B" opacity="0.5""##)
                .count(),
            1
        );
        assert_eq!(output.matches("<circle ").count(), 1);
        assert!(
            output.contains(r##"<circle cx="65" cy="45" r="1" fill="#50545B" opacity="0.5"/>"##)
        );
        assert!(output.contains(r##"clip-path="url(#plot0)""##));
    }

    #[test]
    fn stacked_usage_svg_draws_segments_and_escapes_series_labels() {
        let label = "</title><script>alert(\"x\")</script>&'";
        let output = svg(
            json!({"id":"trend","type":"usage-chart","x":10,"y":20,"width":90,"height":100,
            "series":[{"label":label,"color":"#123456","values":[0.25,-1,0]},
                      {"label":"second","color":"#654321","values":[0.5,0.5,0]}]}),
        );
        assert!(output.contains(r##"<rect x="10" y="95" width="29" height="25"/>"##));
        assert!(output.contains(r##"<rect x="10" y="45" width="29" height="50"/>"##));
        assert!(output.contains(r##"<rect x="40" y="70" width="29" height="50"/>"##));
        assert_eq!(
            output.matches("<rect ").count(),
            5,
            "background, clip rectangle, and three nonzero segments"
        );
        assert!(output.contains(&format!("<title>{}</title>", xml(label))));
        assert!(!output.contains("<script>"));
        assert!(!output.contains("foreignObject"));
        assert!(!output.contains("href="));
    }

    #[test]
    fn candle_svg_anchors_buckets_to_latest_day_and_counts_zero_in_ohlc() {
        let output = svg(
            json!({"id":"candles","type":"usage-chart","x":10,"y":20,"width":100,"height":101,
            "variant":"candles","bucketSize":3,
            "series":[{"label":"daily","color":"#123456","values":[0.9,-1,0,0.8,0.4]}]}),
        );
        assert_eq!(output.matches("<line ").count(), 2);
        assert!(
            output.contains(r##"<line x1="35" x2="35" y1="30" y2="30"/>"##),
            "first bucket must contain only the first two days"
        );
        assert!(
            output.contains(r##"<line x1="85" x2="85" y1="40" y2="120"/>"##),
            "zero is a real low in the last three days"
        );
        assert!(
            output.contains(
                r##"<rect x="69" y="80" width="32" height="40" stroke="none" opacity="1"/>"##
            ),
            "zero is the opening value"
        );
    }

    #[test]
    fn zero_candles_remain_visible_and_unknown_only_candles_are_omitted() {
        let output = svg(
            json!({"id":"zeros","type":"usage-chart","x":0,"y":0,"width":100,"height":101,
            "variant":"candles","bucketSize":2,
            "series":[{"label":"zero","color":"#123456","values":[0,0,-1]},
                      {"label":"unknown","color":"#654321","values":[-1,-1,-1]}]}),
        );
        assert_eq!(output.matches("<line ").count(), 2);
        assert_eq!(
            output
                .matches(r##"height="1" stroke="none" opacity="1""##)
                .count(),
            2
        );
        assert_eq!(output.matches(r##"y1="100" y2="100""##).count(), 2);
    }
}
