use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::System::EventLog::{
        DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_INFORMATION_TYPE,
        EVENTLOG_WARNING_TYPE,
    },
};

pub(super) fn event(id: u32, warning: bool, message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        let source = RegisterEventSourceW(null(), w!("DesktopController"));
        if !source.is_null() {
            let kind = if warning {
                EVENTLOG_WARNING_TYPE
            } else {
                EVENTLOG_INFORMATION_TYPE
            };
            ReportEventW(
                source,
                kind,
                0,
                id,
                null_mut(),
                1,
                0,
                &message.as_ptr(),
                null(),
            );
            DeregisterEventSource(source);
        }
    }
}
