use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

use crate::Icon;

/// Serves the design system's icons to GPUI at `icons/<name>.svg`.
///
/// Pass it to `Application::with_assets` so `svg().path(Icon::Close.path())`
/// resolves.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::ALL
            .iter()
            .find(|icon| icon.path() == path)
            .map(|icon| Cow::Borrowed(icon.svg().as_bytes())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Icon::ALL
            .iter()
            .map(|icon| icon.path())
            .filter(|p| p.starts_with(path))
            .map(SharedString::from)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_every_icon_by_path() {
        for icon in Icon::ALL {
            let bytes = Assets.load(icon.path()).unwrap().expect("icon is served");
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.starts_with("<svg xmlns="), "{icon:?}: {svg}");
        }
        assert!(Assets.load("icons/nope.svg").unwrap().is_none());
    }

    #[test]
    fn has_the_title_bar_icons() {
        for icon in [
            Icon::Logo,
            Icon::Minimize,
            Icon::Maximize,
            Icon::Restore,
            Icon::Close,
        ] {
            assert!(Icon::ALL.contains(&icon));
        }
    }
}
