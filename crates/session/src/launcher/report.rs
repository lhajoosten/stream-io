use super::diagnostics::{Receiver, Summary};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reason {
    Complete,
    Cleanup,
    Cancelled,
    Timeout,
    Launch,
    Receiver,
    Decoder,
    Invalid,
    Missing,
}

impl Reason {
    pub fn code(self) -> u8 {
        match self {
            Self::Complete => 0,
            Self::Cancelled => 130,
            Self::Timeout => 124,
            _ => 1,
        }
    }
}

pub struct Report {
    pub reason: Reason,
    pub windowed: bool,
    pub laptop: Receiver,
    pub summary: Option<Summary>,
}

impl Report {
    pub fn empty(windowed: bool, reason: Reason) -> Self {
        Self {
            reason,
            windowed,
            laptop: Receiver::default(),
            summary: None,
        }
    }

    fn receiver_outcome(&self) -> (&'static str, &'static str, &'static str) {
        let reason = if self.reason == Reason::Receiver {
            "laptop_failed"
        } else {
            "inconsistent_or_missing_evidence"
        };
        if !self.laptop.connected {
            (
                reason,
                "Setup incomplete",
                "Check approvals, pairing pins and the host listener locally.",
            )
        } else if !self.laptop.received {
            (
                reason,
                "Receiver stopped",
                "Check the host result and both fixture copies.",
            )
        } else if self.summary.as_ref().is_some_and(|s| s.blits < 600) {
            (
                reason,
                "Playback incomplete",
                "Confirm the selected adapter passed the approved decoder check.",
            )
        } else {
            (
                reason,
                "Missing evidence",
                "Verify the reviewed binaries on both PCs.",
            )
        }
    }

    fn outcome(&self, timing: &str) -> (&'static str, &'static str, &'static str) {
        let host = "Confirm the host and listener have stopped.";
        let adapter = "Confirm the selected adapter passed the approved decoder check.";
        let binaries = "Verify the reviewed binaries on both PCs.";
        match self.reason {
            Reason::Complete => (
                "complete",
                "Playback complete",
                if timing == "outside_limits" {
                    "Record this as a timing failure."
                } else {
                    "Check the host result and visible playback separately."
                },
            ),
            Reason::Cancelled => ("cancelled", "Cancelled", host),
            Reason::Timeout => ("timeout", "Timed out", host),
            Reason::Launch => (
                "launch_failed",
                "Launch failed",
                "Verify the approved executable paths locally.",
            ),
            Reason::Decoder if !self.laptop.received => (
                "decoder_failed",
                "Player stopped before transfer was confirmed",
                "Cause unverified. Check approvals, pairing, the host and both fixture copies.",
            ),
            Reason::Decoder => ("decoder_failed", "Decoder stopped", adapter),
            Reason::Invalid => ("invalid_diagnostics", "Invalid diagnostics", binaries),
            Reason::Receiver | Reason::Missing => self.receiver_outcome(),
            Reason::Cleanup => unreachable!(),
        }
    }

    fn rate(&self) -> String {
        match &self.summary {
            Some(s) if s.elapsed > 0 => {
                let seconds = s.elapsed as f64 / 10_000_000.0;
                format!(
                    "{:.4} distinct GDI blits/s over {seconds} s",
                    s.blits as f64 / seconds
                )
            }
            _ => "Distinct GDI blits/s unknown".into(),
        }
    }

    pub fn text(&self) -> String {
        let view = if self.windowed { "windowed" } else { "fixed" };
        if self.reason == Reason::Cleanup {
            return format!(
                "Synthetic 1080p60 (600 pictures) - Cleanup unconfirmed - {view} requested\n\
                All observations withheld. Stop both setup processes and verify listener closure.\n"
            );
        }
        let timing = match &self.summary {
            Some(s) if self.reason == Reason::Complete && s.within => "within_limits",
            Some(_) if self.reason == Reason::Complete => "outside_limits",
            _ => "unknown",
        };
        let (reason, result, action) = self.outcome(timing);
        let (connection, auth) = if self.laptop.connected {
            ("authenticated", "confirmed")
        } else {
            ("unconfirmed", "unconfirmed")
        };
        let (received, transfer) = if self.laptop.received {
            ("600", "600/600")
        } else {
            ("incomplete_or_unconfirmed", "unconfirmed")
        };
        let counter = |value: fn(&Summary) -> i64| {
            self.summary
                .as_ref()
                .map_or_else(|| "unknown".into(), |s| value(s).to_string())
        };
        let decoded = counter(|s| s.verified);
        let blits = counter(|s| s.blits);
        let drops = counter(|s| s.drops);
        let stalls = counter(|s| s.stalls);
        let rate = self.rate();
        format!(
            "synthetic_setup={reason} requested_view={view} connection={connection} received={received}\n\
            native_decoded={decoded} distinct_gdi_blits={blits} drops={drops}\n\
            received_timing={timing} hardware_decode=unverified host_encoding=unverified physical_display=unverified\n\n\
            Synthetic 1080p60 (600 pictures) - {result} - {view} requested\n\
            Authentication {auth} | Transfer {transfer}\n\
            Native decode {decoded} | Distinct GDI blits {blits} | Drops {drops}\n\
            Timing {} | Stalls {stalls}\n\
            Local playback (start to summary) - {rate}\n\
            Unverified - host encoding, hardware use, physical refresh, network cause, end-to-end latency.\n\
            {action}\n",
            timing.replace('_', " ")
        )
    }
}
