//! MD3E cards: pure color surface, 12px corner radius, zero static border, zero static shadow.
//! Light cards are pure #FFFFFF over the #F2EDF7 page; dark cards are #211F26 over #141218.

use crate::theme::tokens::{ColorTokens, ShapeScale};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardVariant {
    Filled,
    Elevated,
    Outlined,
}

pub struct Card {
    inner: Div,
}

impl Card {
    pub fn new(tokens: &ColorTokens, _dark: bool, _variant: CardVariant) -> Self {
        // 视觉铁律：所有卡片共用纯色面（Light #FFFFFF / Dark #211F26），
        // 不再有任何 1px outline_variant 边框或静止阴影；层级仅靠页面底色与间距体现。
        let inner = v_flex()
            .w_full()
            .rounded(px(ShapeScale::CARD_RADIUS))
            .bg(tokens.surface_container_low)
            .text_color(tokens.on_surface);
        Self { inner }
    }

    pub fn filled(tokens: &ColorTokens, dark: bool) -> Self {
        Self::new(tokens, dark, CardVariant::Filled)
    }

    pub fn elevated(tokens: &ColorTokens, dark: bool) -> Self {
        Self::new(tokens, dark, CardVariant::Elevated)
    }

    pub fn outlined(tokens: &ColorTokens, dark: bool) -> Self {
        Self::new(tokens, dark, CardVariant::Outlined)
    }

    pub fn p(mut self, value: Pixels) -> Self {
        self.inner = self.inner.p(value);
        self
    }

    pub fn px(mut self, value: Pixels) -> Self {
        self.inner = self.inner.px(value);
        self
    }

    pub fn py(mut self, value: Pixels) -> Self {
        self.inner = self.inner.py(value);
        self
    }

    pub fn pt(mut self, value: Pixels) -> Self {
        self.inner = self.inner.pt(value);
        self
    }

    pub fn pb(mut self, value: Pixels) -> Self {
        self.inner = self.inner.pb(value);
        self
    }

    pub fn gap(mut self, value: Pixels) -> Self {
        self.inner = self.inner.gap(value);
        self
    }

    pub fn flex_1(mut self) -> Self {
        self.inner = self.inner.flex_1();
        self
    }

    pub fn relative(mut self) -> Self {
        self.inner = self.inner.relative();
        self
    }

    pub fn overflow_hidden(mut self) -> Self {
        self.inner = self.inner.overflow_hidden();
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.inner = self.inner.child(child);
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        self.inner = self.inner.children(children);
        self
    }

    pub fn into_any(self) -> AnyElement {
        self.inner.into_any_element()
    }
}

impl IntoElement for Card {
    type Element = Div;

    fn into_element(self) -> Self::Element {
        self.inner
    }
}
