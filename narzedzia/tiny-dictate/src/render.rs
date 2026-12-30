use eframe::egui;

/// Rysuje podgląd (do 2 linii): zawsze **najnowszą końcówkę** tekstu; potwierdzona część jasna,
/// otwarta przygaszona. Gdy się nie mieści, początek jest ucinany i poprzedzany „…".
pub fn draw_preview(
    ui: &mut egui::Ui,
    confirmed: &str,
    dim: &str,
    font_size: f32,
    max_w: f32,
    col_main: egui::Color32,
    col_dim: egui::Color32,
) {
    const MAX_LINES: usize = 2;
    let base = egui::FontId::new(font_size, egui::FontFamily::Proportional);
    let nc = confirmed.chars().count();
    let chars: Vec<char> = confirmed.chars().chain(dim.chars()).collect();
    if chars.is_empty() {
        return;
    }
    let ell = "…";
    let ell_w = ui
        .painter()
        .layout_no_wrap(ell.to_owned(), base.clone(), col_dim)
        .size()
        .x;
    let wrap_w = (max_w - ell_w).max(1.0); // rezerwa na „…" z lewej

    let rows_of = |ui: &egui::Ui, s: &str| -> usize {
        let mut j = egui::text::LayoutJob::default();
        j.wrap.max_width = wrap_w;
        j.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: base.clone(),
                color: col_main,
                ..Default::default()
            },
        );
        ui.fonts(|f| f.layout_job(j)).rows.len()
    };

    let mut start = 0usize;
    let full: String = chars.iter().collect();
    if rows_of(ui, &full) > MAX_LINES {
        let fits = |s: &[char], ui: &egui::Ui| -> bool {
            let t: String = s.iter().collect();
            rows_of(ui, &t) <= MAX_LINES
        };
        // przybliżenie: ile znaków mieści się w MAX_LINES liniach; potem binary search po sufiksach
        let avg_w = (font_size * 0.5).max(1.0);
        let est = ((MAX_LINES as f32 * wrap_w) / avg_w).ceil() as usize + 12;
        let guess = chars.len().saturating_sub(est);
        let (mut lo, mut hi) = if fits(&chars[guess..], ui) {
            // szacunek był zbyt ostrożny — szukaj dłuższego ogona (mniejszego start) w [0, guess]
            (0usize, guess)
        } else {
            (guess, chars.len())
        };
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(&chars[mid..], ui) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        start = lo;
    }

    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_w;
    job.wrap.max_rows = MAX_LINES;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    if start > 0 {
        job.append(
            ell,
            0.0,
            egui::TextFormat {
                font_id: base.clone(),
                color: col_dim,
                ..Default::default()
            },
        );
    }
    if start < nc {
        let bright: String = chars[start..nc.min(chars.len())].iter().collect();
        if !bright.is_empty() {
            job.append(
                &bright,
                0.0,
                egui::TextFormat {
                    font_id: base.clone(),
                    color: col_main,
                    ..Default::default()
                },
            );
        }
    }
    let dim_from = start.max(nc);
    if dim_from < chars.len() {
        let d: String = chars[dim_from..].iter().collect();
        job.append(
            &d,
            0.0,
            egui::TextFormat {
                font_id: base,
                color: col_dim,
                ..Default::default()
            },
        );
    }
    ui.add(egui::Label::new(job));
}
