#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::{
    io::{self, Read},
    process::{Child, Command, ExitStatus},
    time::{Duration, Instant},
};

pub trait Decompiler: Sync {
    fn name(&self) -> &str;
    // the source, and the CPU time the decompiler used (its own and its children's)
    fn decompile(&self, bytecode: &[u8]) -> (Result<String, String>, Duration);
}

// A running decompiler, watched until it ends: Unix reaps it with wait4, so its CPU time (its
// own and its reaped children's) comes back with its status
#[cfg(unix)]
struct Watch;

#[cfg(unix)]
impl Watch {
    fn new(_: &Child) -> io::Result<Watch> {
        Ok(Watch)
    }

    // None on a timeout, with the child still running
    fn wait(&self, child: &mut Child, limit: Duration) -> io::Result<Option<(ExitStatus, Duration)>> {
        let pid = child.id() as libc::pid_t;
        let started = Instant::now();
        let mut nap = Duration::from_micros(20);
        loop {
            let mut status = 0;
            // SAFETY: rusage is plain data, and wait4 only writes to the two pointers
            let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
            let reaped = unsafe { libc::wait4(pid, &mut status, libc::WNOHANG, &mut usage) };
            if reaped == pid {
                let time = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
                return Ok(Some((ExitStatus::from_raw(status), time(usage.ru_utime) + time(usage.ru_stime))));
            }
            if reaped < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if started.elapsed() >= limit {
                return Ok(None);
            }
            std::thread::sleep(nap);
            nap = (nap * 2).min(Duration::from_millis(1));
        }
    }

    fn kill(&self, child: &mut Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    // killed by a signal, or a Rust panic's exit status
    fn crashed(status: ExitStatus) -> bool {
        status.code().is_none_or(|code| code == 101)
    }
}

// Windows puts the decompiler in a job object: the job's accounting counts the CPU time of every
// process in it, the decompiler's children included, and killing the job kills all of them. A
// command that goes through an app execution alias (WindowsApps\python.exe and the like) starts
// its real program outside the job, so give a decompiler its real path
#[cfg(windows)]
struct Watch {
    job: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Watch {
    fn new(child: &Child) -> io::Result<Watch> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: a new unnamed job with default security; the child's handle is open while it's borrowed
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let watch = Watch { job };
        if unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(watch)
    }

    // None on a timeout, with the child still running
    fn wait(&self, child: &mut Child, limit: Duration) -> io::Result<Option<(ExitStatus, Duration)>> {
        use windows_sys::Win32::System::JobObjects::{JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation, QueryInformationJobObject};
        let started = Instant::now();
        let mut nap = Duration::from_micros(20);
        loop {
            if let Some(status) = child.try_wait()? {
                // SAFETY: the accounting struct is plain data of the size passed
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
                let size = size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32;
                let ok = unsafe { QueryInformationJobObject(self.job, JobObjectBasicAccountingInformation, (&raw mut info).cast(), size, std::ptr::null_mut()) };
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                // in 100 ns ticks
                let ticks = (info.TotalUserTime + info.TotalKernelTime) as u64;
                return Ok(Some((status, Duration::from_nanos(ticks * 100))));
            }
            if started.elapsed() >= limit {
                return Ok(None);
            }
            std::thread::sleep(nap);
            nap = (nap * 2).min(Duration::from_millis(1));
        }
    }

    fn kill(&self, child: &mut Child) {
        // SAFETY: the job handle is open until drop
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1) };
        let _ = child.wait();
    }

    // a Rust panic's exit status, or an exception's NTSTATUS (0xC0000005, an access violation, and
    // the like) where Unix would have a signal
    fn crashed(status: ExitStatus) -> bool {
        status.code().is_none_or(|code| code == 101 || (code as u32) >= 0xC000_0000)
    }
}

#[cfg(windows)]
impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the job handle came from CreateJobObjectW and is closed once
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job) };
    }
}

// Every decompiler runs the same way, as a command: `name=program args...` where `{}` is
// replaced by the path of a raw (unencoded) bytecode file, appended when absent. The source is
// read from stdout. A clean non-zero exit is a refusal: the decompiler said it can't do this
// one, which is no wrong output. A crash (killed by a signal, or a Rust panic's exit status
// 101) or a run past 30 seconds is a failure.
pub struct External {
    name: String,
    argv: Vec<String>,
}

impl External {
    pub fn parse(spec: &str) -> Result<External, String> {
        let (name, command) = spec.split_once('=').ok_or("expected name=command")?;
        let mut argv = command.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        if argv.is_empty() {
            return Err("empty command".into());
        }
        if !argv.iter().any(|a| a.contains("{}")) {
            argv.push("{}".into());
        }
        Ok(External { name: name.to_string(), argv })
    }

    // The command, with the size and time of every file it names: another stamp means the
    // decompiler may answer differently now. What a web API runs behind it can't be seen from here
    pub fn stamp(&self) -> String {
        let file = |a: &String| {
            let m = std::fs::metadata(a).ok()?;
            let time = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(format!("{} {}", m.len(), time.as_nanos()))
        };
        self.argv.iter().map(|a| format!("{a}\t{}\n", file(a).unwrap_or_default())).collect()
    }
}

impl Decompiler for External {
    fn name(&self) -> &str {
        &self.name
    }

    fn decompile(&self, bytecode: &[u8]) -> (Result<String, String>, Duration) {
        match self.run(bytecode) {
            Ok(done) => done,
            Err(e) => (Err(e), Duration::ZERO),
        }
    }
}

impl External {
    fn run(&self, bytecode: &[u8]) -> Result<(Result<String, String>, Duration), String> {
        let file = tempfile::Builder::new().suffix(".luauc").tempfile().map_err(|e| e.to_string())?;
        std::fs::write(file.path(), bytecode).map_err(|e| e.to_string())?;
        let path = file.path().to_string_lossy();
        let argv = self.argv.iter().map(|a| a.replace("{}", &path)).collect::<Vec<_>>();

        let mut child = Command::new(&argv[0])
            .args(&argv[1..])
            .env("RAYON_NUM_THREADS", "1")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", argv[0]))?;
        let watch = match Watch::new(&child) {
            Ok(w) => w,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("watch {}: {e}", argv[0]));
            }
        };
        let mut stdout = child.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stdout.read_to_end(&mut text);
            text
        });
        match watch.wait(&mut child, Duration::from_secs(30)).map_err(|e| e.to_string())? {
            Some((status, cpu)) => {
                let text = String::from_utf8_lossy(&reader.join().unwrap()).into_owned();
                if status.success() {
                    return Ok((Ok(text), cpu));
                }
                let mut error = String::new();
                let _ = child.stderr.take().unwrap().read_to_string(&mut error);
                let why = error.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().to_string();
                let error = match status.code() {
                    Some(code) if !Watch::crashed(status) => format!("unsupported (exit {code}): {why}"),
                    _ => format!("crashed ({status}): {why}"),
                };
                Ok((Err(error), cpu))
            }
            None => {
                watch.kill(&mut child);
                Ok((Err("timeout".into()), Duration::from_secs(30)))
            }
        }
    }
}
