//! Couche `tracing` : chaque événement devient une entrée du journal de la console.

use std::fmt::{self, Write as _};

use tracing::field::{Field, Visit};
use tracing_subscriber::layer::Context;
use tracing_subscriber::Layer;

use crate::{ConsoleHandle, Level, LogRecord};

pub struct ConsoleLayer {
    handle: ConsoleHandle,
}

impl ConsoleLayer {
    pub(crate) fn new(handle: ConsoleHandle) -> Self {
        Self { handle }
    }
}

/// Message, puis les autres champs en `nom=valeur`.
#[derive(Default)]
struct Fields {
    message: String,
    extra: String,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.extra, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.extra, " {}={value:?}", field.name());
        }
    }
}

impl<S: tracing::Subscriber> Layer<S> for ConsoleLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let level = match *metadata.level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            tracing::Level::DEBUG => Level::Debug,
            tracing::Level::TRACE => Level::Trace,
        };
        self.handle.log(LogRecord {
            time: chrono::Local::now(),
            level,
            target: metadata.target().to_string(),
            message: fields.message + &fields.extra,
        });
    }
}
