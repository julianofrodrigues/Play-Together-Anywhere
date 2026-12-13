//! (v0.5.4) Caixa de um lugar só entre a captura e o codificador.
//!
//! Antes havia uma fila (`sync_channel(1)`) e, com o codificador ocupado, o
//! quadro **novo** era descartado: o codificador recebia em seguida o quadro
//! velho que estava na fila, com até um quadro inteiro de atraso a mais. Aqui o
//! quadro novo **substitui** o que ainda não foi pego, então o codificador
//! sempre recebe a imagem mais recente.

use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

struct Inner<T> {
    item: Option<T>,
    closed: bool,
}

pub struct Mailbox<T> {
    inner: Mutex<Inner<T>>,
    ready: Condvar,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        Self { inner: Mutex::new(Inner { item: None, closed: false }), ready: Condvar::new() }
    }
}

impl<T> Mailbox<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Guarda `item`, trocando o que ainda não foi pego. `Ok(true)` se havia um quadro
    /// esperando (ele foi descartado). `Err(item)` se a caixa foi fechada.
    pub fn put(&self, item: T) -> Result<bool, T> {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if g.closed {
            return Err(item);
        }
        let replaced = g.item.replace(item).is_some();
        drop(g);
        self.ready.notify_one();
        Ok(replaced)
    }

    /// Espera até `timeout` por um item. Mesmo contrato de `Receiver::recv_timeout`:
    /// `Disconnected` depois de fechada e vazia.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<T, RecvTimeoutError> {
        let deadline = Instant::now() + timeout;
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(item) = g.item.take() {
                return Ok(item);
            }
            if g.closed {
                return Err(RecvTimeoutError::Disconnected);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(RecvTimeoutError::Timeout);
            }
            g = self.ready.wait_timeout(g, deadline - now).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    /// Nenhum item esperando (o outro lado já pegou o último).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).item.is_none()
    }

    /// Fecha a caixa (qualquer um dos lados terminou). O item pendente é descartado.
    pub fn close(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.closed = true;
        g.item = None;
        drop(g);
        self.ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn newest_item_replaces_the_one_not_taken_yet() {
        let m = Mailbox::new();
        assert_eq!(m.put(1), Ok(false));
        assert_eq!(m.put(2), Ok(true), "o quadro velho foi descartado");
        assert_eq!(m.recv_timeout(Duration::from_millis(1)), Ok(2), "o codificador recebe o mais novo");
        assert_eq!(m.recv_timeout(Duration::from_millis(5)), Err(RecvTimeoutError::Timeout));
    }

    #[test]
    fn closing_wakes_the_waiting_side_and_refuses_new_items() {
        let m = Arc::new(Mailbox::<u32>::new());
        let w = m.clone();
        let waiter = std::thread::spawn(move || w.recv_timeout(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        m.close();
        assert_eq!(waiter.join().unwrap(), Err(RecvTimeoutError::Disconnected));
        assert_eq!(m.put(5), Err(5));
    }

    #[test]
    fn waiting_side_wakes_up_when_an_item_arrives() {
        let m = Arc::new(Mailbox::new());
        let w = m.clone();
        let waiter = std::thread::spawn(move || w.recv_timeout(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        m.put(7u8).unwrap();
        assert_eq!(waiter.join().unwrap(), Ok(7));
    }
}
