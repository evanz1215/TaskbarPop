//! 群組與 App 的名稱欄：邊打邊回報可以存的名稱。清空時回報原本的名稱，離開欄位後也還原成它。

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

pub enum NameEvent {
    /// 還在輸入中。
    Typing(String),
    /// 離開欄位；changed 是名稱和進來時不同。輔助工具直接填值時也是這個，因為欄位可能沒有焦點。
    Left { name: String, changed: bool },
}

pub struct NameBox {
    pub input: Entity<InputState>,
    label: SharedString,
    /// App 的名稱欄平常看不到框。
    plain: bool,
    original: String,
    max_length: usize,
    /// 上一次的長度；檔案裡原本就太長的名稱可以改短，但是不能再變長。
    length: usize,
}

impl EventEmitter<NameEvent> for NameBox {}

impl NameBox {
    pub fn new(name: &str, plain: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_string()));
        cx.subscribe_in(&input, window, Self::on_input).detach();
        Self { input, label: "".into(), plain, original: name.into(), max_length: usize::MAX, length: name.chars().count() }
    }

    /// 最多可以打幾個字，貼上時只留前面的。
    pub fn max_length(mut self, max: usize) -> Self {
        self.max_length = max;
        self
    }

    fn limit_length(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        let (length, limit) = (text.chars().count(), self.max_length.max(self.length));
        self.length = length.min(limit);
        if length > limit {
            let text: String = text.chars().take(limit).collect();
            self.input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn on_input(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Focus => self.original = self.edited_name(cx),
            // 選字途中的內容不能存；選好或取消後會再通知一次。
            InputEvent::Change if self.input.read(cx).is_composing() => {}
            InputEvent::Change if self.is_focused(window, cx) => {
                self.limit_length(window, cx);
                cx.emit(NameEvent::Typing(self.edited_name(cx)));
            }
            InputEvent::Change | InputEvent::Blur => {
                let name = self.edited_name(cx);
                let changed = name != self.original;
                self.show(&name, window, cx);
                if changed || matches!(event, InputEvent::Blur) {
                    cx.emit(NameEvent::Left { name, changed });
                }
            }
            _ => {}
        }
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    /// 可以存的名稱，不會是空的。
    pub fn edited_name(&self, cx: &App) -> String {
        let text = self.input.read(cx).value();
        let name = text.trim();
        if name.is_empty() { self.original.clone() } else { name.to_string() }
    }

    /// 換成另一個名稱，不算使用者的輸入。
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.original = name.into();
        self.length = name.chars().count();
        // 內容相同就不碰，游標才不會跳走。
        if *self.input.read(cx).value() != *name {
            self.input.update(cx, |input, cx| input.set_value(name.to_string(), window, cx));
        }
    }

    pub fn set_label(&mut self, label: String) {
        self.label = label.into();
    }

    pub fn focus_and_select_all(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }
}

impl Render for NameBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bordered = !self.plain || self.is_focused(window, cx);
        Input::new(&self.input).aria_label(self.label.clone()).when(!bordered, |input| input.appearance(false).px_3())
    }
}
