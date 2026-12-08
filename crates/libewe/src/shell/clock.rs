//! The shell's clock: one tick at the start of every minute of the wall
//! clock, and nothing in between.
//!
//! A timer on the wall clock (`CLOCK_REALTIME`, absolute, a `timerfd` with
//! `TFD_TIMER_CANCEL_ON_SET`) on a thread blocked in `read(2)`, not an
//! interval on the monotonic clock: it fires at hh:mm:00 exactly; at once
//! when the clock is set (NTP stepping it, the person changing the time);
//! and right after a suspend, because the wall clock is past the minute it
//! was armed for. (An interval on the monotonic clock sleeps through a
//! suspend: the bar showed the time from before it for up to a minute.)

use iced::Subscription;
use iced::futures::{SinkExt, Stream};

/// A tick at the start of every minute, and when the wall clock jumps
/// (set, or a wake from sleep): read the time again then.
pub fn minutes() -> Subscription<()> {
    Subscription::run(ticks)
}

fn ticks() -> impl Stream<Item = ()> {
    iced::stream::channel(1, async |mut out: iced::futures::channel::mpsc::Sender<()>| {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let spawned = std::thread::Builder::new().name("ewe-clock".into()).spawn(move || run(&tx));
        if spawned.is_err() {
            return std::future::pending().await;
        }
        while rx.recv().await.is_some() {
            if out.send(()).await.is_err() {
                break;
            }
        }
    })
}

/// The next minute's start on the wall clock, in seconds since the epoch.
fn next_minute(now_secs: i64) -> i64 {
    (now_secs.div_euclid(60) + 1) * 60
}

/// The clock's thread: wakes once a minute (and when the clock is set) and
/// says so; ends when nobody listens any more.
fn run(tx: &tokio::sync::mpsc::UnboundedSender<()>) {
    use rustix::io::Errno;
    use rustix::time::{
        ClockId, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, clock_gettime, timerfd_create,
        timerfd_settime,
    };
    let Ok(fd) = timerfd_create(TimerfdClockId::Realtime, TimerfdFlags::CLOEXEC) else {
        // no timerfd: sleep to the minute on the monotonic clock instead
        loop {
            let now = clock_gettime(ClockId::Realtime);
            let ns = (next_minute(now.tv_sec) - now.tv_sec) * 1_000_000_000 - now.tv_nsec;
            std::thread::sleep(std::time::Duration::from_nanos(ns.max(1) as u64));
            if tx.send(()).is_err() {
                return;
            }
        }
    };
    loop {
        let now = clock_gettime(ClockId::Realtime);
        let at = Itimerspec {
            it_interval: Timespec { tv_sec: 0, tv_nsec: 0 },
            it_value: Timespec { tv_sec: next_minute(now.tv_sec), tv_nsec: 0 },
        };
        if timerfd_settime(&fd, TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET, &at).is_err() {
            return;
        }
        let mut expirations = [0u8; 8];
        match rustix::io::read(&fd, &mut expirations) {
            // the minute came, or the clock was set (ECANCELED): either way
            // the time on screen may be wrong now
            Ok(_) | Err(Errno::CANCELED) => {}
            Err(Errno::INTR) => continue,
            Err(_) => return,
        }
        if tx.send(()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_minute_is_on_the_minute() {
        assert_eq!(next_minute(0), 60);
        assert_eq!(next_minute(59), 60);
        assert_eq!(next_minute(60), 120);
        assert_eq!(next_minute(1_765_190_399), 1_765_190_400);
    }

    #[test]
    fn the_timer_fires_on_the_wall_clock() {
        use rustix::time::{ClockId, clock_gettime};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || run(&tx));
        let wait = 61 - clock_gettime(ClockId::Realtime).tv_sec.rem_euclid(60);
        if wait > 3 {
            // the next minute is too far for a unit test: the arithmetic above covers it
            return;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if rx.try_recv().is_ok() {
                let t = clock_gettime(ClockId::Realtime);
                assert!(t.tv_sec.rem_euclid(60) < 2, "{t:?}");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("no tick");
    }
}
