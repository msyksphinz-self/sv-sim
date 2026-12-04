//! システムタスク・関数の表 (IEEE 1800-2023 §20、§21、plan.md §1.3、N-3)。

use svsim_logic::fmt::FmtRadix;
use svsim_mir::*;

#[test]
fn names_are_unique_and_round_trip() {
    let mut names: Vec<&str> = SYS_TASKS.iter().map(|t| t.name).collect();
    names.extend(SYS_FUNCS.iter().map(|f| f.name));
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n, "task and function names must be unique");
    for t in SysTaskId::all() {
        assert_eq!(SysTaskId::from_name(t.name()), Some(t));
        assert!(t.name().starts_with('$'));
    }
    for f in SysFuncId::all() {
        assert_eq!(SysFuncId::from_name(f.name()), Some(f));
    }
}

/// plan.md §1.3 の M1 で実行するもの (v2.3 で `$sformat`/`$swrite` 系を追加)。
#[test]
fn m1_executed_tasks() {
    for n in [
        "$display",
        "$displayb",
        "$displayo",
        "$displayh",
        "$write",
        "$writeb",
        "$writeo",
        "$writeh",
        "$strobe",
        "$strobeb",
        "$strobeo",
        "$strobeh",
        "$monitor",
        "$monitorb",
        "$monitoro",
        "$monitorh",
        "$monitoron",
        "$monitoroff",
        "$finish",
        "$stop",
        "$timeformat",
        "$printtimescale",
        "$readmemh",
        "$readmemb",
        "$dumpfile",
        "$dumpvars",
        "$dumpon",
        "$dumpoff",
        "$dumpall",
        "$dumpflush",
        "$dumplimit",
        "$sformat",
        "$swrite",
        "$swriteb",
        "$swriteo",
        "$swriteh",
    ] {
        let t = SysTaskId::from_name(n).unwrap_or_else(|| panic!("{n} missing"));
        assert_eq!(t.info().support, Support::Exec, "{n}");
    }
    for n in [
        "$time",
        "$stime",
        "$realtime",
        "$signed",
        "$unsigned",
        "$rtoi",
        "$itor",
        "$realtobits",
        "$bitstoreal",
        "$clog2",
        "$random",
        "$test$plusargs",
        "$value$plusargs",
    ] {
        let f = SysFuncId::from_name(n).unwrap_or_else(|| panic!("{n} missing"));
        assert_eq!(f.info().support, Support::Exec, "{n}");
    }
}

#[test]
fn vcs_noop_and_unsupported() {
    for n in [
        "$fsdbDumpfile",
        "$fsdbDumpvars",
        "$fsdbDumpon",
        "$fsdbDumpoff",
        "$vcdpluson",
        "$vcdplusoff",
    ] {
        assert_eq!(
            SysTaskId::from_name(n).unwrap().info().support,
            Support::NoOp
        );
    }
    // ファイル I/O (§21.3) は M2。
    assert!(matches!(
        SysTaskId::from_name("$fdisplay").unwrap().info().support,
        Support::Unsupported { until: "M2" }
    ));
    assert!(matches!(
        SysFuncId::from_name("$fopen").unwrap().info().support,
        Support::Unsupported { .. }
    ));
}

/// N-3: 副作用のあるシステム関数。
#[test]
fn side_effects() {
    assert!(SysFuncId::Random.info().has_side_effects);
    assert!(SysFuncId::ValuePlusargs.info().has_side_effects);
    assert!(!SysFuncId::Time.info().has_side_effects);
    assert!(!SysFuncId::TestPlusargs.info().has_side_effects);
    assert!(!SysFuncId::Clog2.info().has_side_effects);
    assert!(SysFuncId::Clog2.info().constant);
    assert!(!SysFuncId::Random.info().constant);
}

#[test]
fn display_family_attributes() {
    let d = SysTaskId::DisplayH.info();
    assert_eq!(d.default_radix, Some(FmtRadix::Hex));
    assert!(d.newline && d.args.is_formatted());
    assert_eq!(d.args.format_start(), Some(0));
    assert!(!SysTaskId::Write.info().newline);
    assert_eq!(SysTaskId::StrobeB.info().exec, TaskExec::Strobe);
    assert_eq!(SysTaskId::Monitor.info().exec, TaskExec::Monitor);
    assert_eq!(SysTaskId::Display.info().exec, TaskExec::Immediate);
}

/// §21.3.3: `$swrite(out, …)`、`$sformat(out, format, …)`。
#[test]
fn string_output_tasks() {
    let sw = SysTaskId::SWriteH.info();
    assert_eq!(sw.args.kind_of(0), Some(ArgKind::Lvalue));
    assert_eq!(sw.args.format_start(), Some(1));
    assert_eq!(sw.default_radix, Some(FmtRadix::Hex));
    assert!(sw.args.accepts_count(1));
    let sf = SysTaskId::SFormat.info();
    assert_eq!(sf.args.kind_of(0), Some(ArgKind::Lvalue));
    assert_eq!(sf.args.kind_of(1), Some(ArgKind::Formatted));
    assert_eq!(sf.args.format_start(), Some(1));
    assert!(!sf.args.accepts_count(1) && sf.args.accepts_count(2) && sf.args.accepts_count(9));
}

#[test]
fn arg_rules() {
    let fin = SysTaskId::Finish.info().args;
    assert!(fin.accepts_count(0) && fin.accepts_count(1) && !fin.accepts_count(2));
    assert_eq!(fin.kind_of(0), Some(ArgKind::ConstInt));
    assert_eq!(fin.kind_of(1), None);
    let rm = SysTaskId::ReadMemH.info().args;
    assert!(!rm.accepts_count(1) && rm.accepts_count(2) && rm.accepts_count(4));
    assert!(!rm.accepts_count(5));
    assert_eq!(rm.kind_of(1), Some(ArgKind::Memory));
    let dv = SysTaskId::DumpVars.info().args;
    assert!(dv.accepts_count(0) && dv.accepts_count(10));
    assert_eq!(dv.kind_of(5), Some(ArgKind::ScopeOrSignal));
    assert_eq!(
        SysFuncId::Random.info().args.kind_of(0),
        Some(ArgKind::Lvalue)
    );
    assert!(!SysTaskId::Finish.info().args.is_formatted());
}

/// 戻り値の型 (§20.3、§20.5、§11.7)。
#[test]
fn return_types() {
    assert_eq!(SysFuncId::Time.info().ret_type(None), Some(VType::TIME));
    assert_eq!(
        SysFuncId::STime.info().ret_type(None),
        Some(VType::int(32, false, true))
    );
    assert_eq!(SysFuncId::RealTime.info().ret_type(None), Some(VType::Real));
    assert_eq!(
        SysFuncId::Random.info().ret_type(None),
        Some(VType::INTEGER)
    );
    let u8_ = VType::int(8, false, true);
    assert_eq!(
        SysFuncId::Signed.info().ret_type(Some(u8_)),
        Some(VType::int(8, true, true))
    );
    assert_eq!(
        SysFuncId::Unsigned.info().ret_type(Some(VType::INT)),
        Some(VType::int(32, false, false))
    );
    assert_eq!(SysFuncId::Signed.info().ret_type(Some(VType::Real)), None);
}
