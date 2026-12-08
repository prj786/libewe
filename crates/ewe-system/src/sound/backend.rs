//! The sound watcher, and which graph source runs under it.

use super::Model;
use super::graph::Graph;
use crate::{Watch, watch::dedup};

/// Watch sound: the whole model now and on every change (see the crate docs).
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    super::hub::subscribe(move |g| emit(g.sound()))
}

/// The process's one graph source: libpipewire with the `pipewire` feature
/// (unless `EWE_SYSTEM_PW_DUMP=1`), else `pw-dump --monitor`.
pub(crate) fn start_source(publish: impl Fn(Graph) + Send + 'static) -> Watch {
    #[cfg(feature = "pipewire")]
    if std::env::var_os("EWE_SYSTEM_PW_DUMP").is_none() {
        return super::native::start(publish);
    }
    super::pwdump::start(publish)
}
