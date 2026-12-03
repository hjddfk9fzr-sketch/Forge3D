use egui_macroquad::egui::{self, Color32};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Theme {
    Dark,
    Light,
}
impl Theme {
    pub fn load(scale_path: Option<&Path>) -> Self {
        match scale_path
            .and_then(|p| std::fs::read_to_string(p.with_file_name("editor-theme")).ok())
            .as_deref()
            .map(str::trim)
        {
            Some("light") => Self::Light,
            _ => Self::Dark,
        }
    }
    pub fn save(self, scale_path: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(scale_path.parent().unwrap())?;
        std::fs::write(
            scale_path.with_file_name("editor-theme"),
            match self {
                Self::Dark => "dark",
                Self::Light => "light",
            },
        )
    }
    pub fn apply(self, ctx: &egui::Context) {
        let dark = self == Self::Dark;
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let mut style = (*ctx.style()).clone();
        let mut v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let rgb = Color32::from_rgb;
        let (panel, header, line, accent, selected) = if dark {
            (
                rgb(32, 38, 47),
                rgb(23, 28, 36),
                rgb(61, 74, 90),
                rgb(117, 207, 255),
                rgb(35, 72, 97),
            )
        } else {
            (
                rgb(248, 250, 253),
                rgb(228, 235, 243),
                rgb(181, 193, 207),
                rgb(0, 81, 133),
                rgb(195, 225, 249),
            )
        };
        v.panel_fill = panel;
        v.window_fill = panel;
        v.faint_bg_color = header;
        v.widgets.noninteractive.bg_stroke.color = line;
        v.selection.bg_fill = selected;
        v.selection.stroke = egui::Stroke::new(1.5_f32, accent);
        v.hyperlink_color = accent;
        v.window_stroke = egui::Stroke::new(1_f32, line);
        v.widgets.active.bg_stroke.color = accent;
        v.widgets.hovered.bg_stroke.color = accent;
        style.visuals = v;
        style.spacing.interact_size.y = 24.;
        style.spacing.item_spacing = egui::vec2(7., 5.);
        style.spacing.button_padding = egui::vec2(8., 3.);
        ctx.set_style(style);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_is_saved_separately_from_editor_scale() {
        let folder = tempfile::tempdir().unwrap();
        let scale = folder.path().join("editor-scale");
        std::fs::write(&scale, "150").unwrap();
        assert_eq!(Theme::load(Some(&scale)), Theme::Dark);
        for value in [Theme::Light, Theme::Dark] {
            value.save(&scale).unwrap();
            assert_eq!(Theme::load(Some(&scale)), value)
        }
        assert_eq!(std::fs::read_to_string(scale).unwrap(), "150");
    }
}
