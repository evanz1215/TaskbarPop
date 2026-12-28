//! 照順序執行工作的背景執行緒。Shell 的元件要在 STA 使用，不能放進執行緒集區。

use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use futures::channel::oneshot;
use taskbarpop_shell::com::Sta;

type Work = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
pub struct Worker(Sender<Work>);

impl Worker {
    pub fn start(name: &str) -> Self {
        let (sender, receiver) = channel::<Work>();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _sta = Sta::enter();
                for work in receiver {
                    work();
                }
            })
            .expect("Windows 要能建立執行緒");
        Self(sender)
    }

    pub fn run<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> oneshot::Receiver<T> {
        let (sender, receiver) = oneshot::channel();
        let _ = self.0.send(Box::new(move || {
            let _ = sender.send(work());
        }));
        receiver
    }

    /// 等到已經排入的工作都做完；時間到了還沒做完時回 false。
    pub fn wait(&self, timeout: Duration) -> bool {
        let (sender, receiver) = channel();
        let _ = self.0.send(Box::new(move || {
            let _ = sender.send(());
        }));
        receiver.recv_timeout(timeout).is_ok()
    }
}
