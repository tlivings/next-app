use std::{io, thread, time::Duration};

pub const GRACE: Duration = Duration::from_secs(3);

pub fn on_termination(quit: impl FnOnce() + Send + 'static) -> io::Result<()> {
    // Block before starting workers so a normal thread can handle termination.
    let mut signals = unsafe { std::mem::zeroed() };
    unsafe {
        libc::sigemptyset(&mut signals);
        libc::sigaddset(&mut signals, libc::SIGTERM);
        libc::sigaddset(&mut signals, libc::SIGINT);
        libc::sigaddset(&mut signals, libc::SIGHUP);
        let code = libc::pthread_sigmask(libc::SIG_BLOCK, &signals, std::ptr::null_mut());
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code));
        }
    }
    thread::spawn(move || {
        let mut received = 0;
        if unsafe { libc::sigwait(&signals, &mut received) } == 0 {
            thread::spawn(|| {
                thread::sleep(GRACE + Duration::from_secs(1));
                std::process::exit(1);
            });
            quit();
        }
    });
    Ok(())
}
