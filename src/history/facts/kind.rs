//! Stable identifiers, conflict and retention policies shared by conversion and exchange.
use anyhow::{Result, ensure};
use chrono::{DateTime, Datelike};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    EventKey,
    LatestEvent,
    LatestRun,
    Timeline,
    Separate,
    LatestAnswer,
    Maximum,
    MostComplete,
    LowestBook,
    LatestPrice,
    PerChoice,
    LatestAt,
    Removed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    Permanent,
    DetailMonths(u16),
    EvaluationDays(u16),
    UntilRemoved,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dating {
    Timeless,
    Day,
    Hour,
    Timestamp,
}
impl Dating {
    pub fn month(self, unit: i64) -> Result<i64> {
        let width = match self {
            Self::Timeless => return Ok(0),
            Self::Day => 86_400_000,
            Self::Hour => 3_600_000,
            Self::Timestamp => 1,
        };
        let date = unit
            .checked_mul(width)
            .and_then(DateTime::from_timestamp_millis);
        let Some(t) = date else {
            anyhow::bail!("Invalid record time")
        };
        Ok(i64::from(t.year()) * 12 + i64::from(t.month0()))
    }
}
pub struct Definition {
    pub kind: Kind,
    pub name: &'static str,
    pub formats: &'static [u32],
    pub writing: u32,
    pub dating: Dating,
    pub rule: Rule,
    pub retention: Retention,
    pub transmit: bool,
    pub description: &'static str,
}
macro_rules! register {
    ($($kind:ident=$id:literal,$name:literal,$versions:expr,$dating:ident,$rule:ident,$keep:expr,$description:literal;)+) => {
        #[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Hash)]
        #[repr(u8)]
        pub enum Kind { $($kind=$id,)+ }
        pub const KINDS:&[Definition]=&[$(Definition{kind:Kind::$kind,name:$name,formats:$versions,writing:1,dating:Dating::$dating,rule:Rule::$rule,retention:$keep,transmit:true,description:$description},)+];
        const _:()={$(
            assert!(!$description.is_empty());
        )+};
        impl TryFrom<i64> for Kind {
            type Error=anyhow::Error;
            fn try_from(value:i64)->Result<Self>{
                match value {$($id=>Ok(Self::$kind),)+_=>anyhow::bail!("Unsupported record kind {value}")}
            }
        }
    }
}
use Retention::*;
register! {
    Events=1,"events",&[1,2],Day,EventKey,DetailMonths(24),"Activity, timing and usage without transcript text.";
    Session=2,"session",&[1],Timeless,LatestEvent,Permanent,"Session relationships, titles, branches and folders.";
    Run=3,"run",&[1],Timestamp,LatestRun,Permanent,"Run totals by project and model.";
    Limits=4,"limits",&[1],Hour,Timeline,Permanent,"Quota readings and reset times.";
    Signin=5,"signin",&[1],Day,Separate,Permanent,"Local account activity.";
    Account=6,"account",&[1],Timeless,LatestAnswer,Permanent,"Account details and the latest usage response.";
    Traffic=7,"traffic",&[1],Day,Maximum,Permanent,"Network counts and sizes, without request bodies.";
    Evaluation=8,"evaluation",&[1,2],Timestamp,MostComplete,EvaluationDays(365),"Evaluation results and their usage.";
    Reference=9,"reference",&[1],Timeless,LowestBook,UntilRemoved,"Saved evaluation references.";
    ListPrice=10,"list price",&[1],Timeless,LatestPrice,Permanent,"Published model rates.";
    Choice=11,"choice",&[1],Timeless,PerChoice,Permanent,"Your settings, names, prices and completion marks.";
}
impl Kind {
    pub fn definition(self) -> &'static Definition {
        &KINDS[self as usize - 1]
    }
    pub fn validate(self, month: i64, format: u32) -> Result<()> {
        let def = self.definition();
        ensure!(def.formats.contains(&format), "Unsupported record format");
        ensure!(
            if def.dating == Dating::Timeless {
                month == 0
            } else {
                month > 0
            },
            "Invalid month"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Choice {
    Name = 1,
    LiveWords,
    Removed,
    Price,
    Done,
}
pub struct Setting {
    pub kind: Choice,
    pub name: &'static str,
    pub rule: Rule,
    pub description: &'static str,
}
pub const CHOICES: &[Setting] = &[
    Setting {
        kind: Choice::Name,
        name: "name",
        rule: Rule::LatestAt,
        description: "Computer display name.",
    },
    Setting {
        kind: Choice::LiveWords,
        name: "live words",
        rule: Rule::LatestAt,
        description: "Whether to share live text.",
    },
    Setting {
        kind: Choice::Removed,
        name: "removed",
        rule: Rule::Removed,
        description: "Removed computer and its last known coverage.",
    },
    Setting {
        kind: Choice::Price,
        name: "price",
        rule: Rule::LatestAt,
        description: "Your model rates.",
    },
    Setting {
        kind: Choice::Done,
        name: "done",
        rule: Rule::LatestAt,
        description: "The step marked complete.",
    },
];
impl Choice {
    pub fn wins(self, new: (i64, [u8; 16]), old: (i64, [u8; 16])) -> bool {
        // For removal the time is the last confirmed endpoint, not the edit time.
        new.0 > old.0 || (new.0 == old.0 && new.1 < old.1)
    }
}
