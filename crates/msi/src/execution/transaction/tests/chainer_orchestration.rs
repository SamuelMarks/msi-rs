//! Multi-package transaction orchestration (`MultiPackageTransactionManager`) unit tests.

use super::super::{
    Committed, InstallState, MultiPackageTransactionManager, RolledBack, Transaction,
    TransactionState, WorkerContext, ERROR_INSTALL_FAILURE, ERROR_SUCCESS,
};
use super::create_test_database;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use crate::package::{Package, PackageMetadata, ProductVersion};
use crate::wix::linker::LinkedDatabase;
use std::collections::HashMap;
use std::fs;
use std::marker::PhantomData;
use std::path::Path;

/// Helper constructing an in-memory [`Package`] with a given name, product code, database, and streams.
///
/// # Arguments
///
/// * `name` - Product display name.
/// * `code` - Canonical `ProductCode` GUID string.
/// * `db` - Relational [`LinkedDatabase`] tables.
/// * `streams` - Embedded cabinet/binary stream byte map.
///
/// # Returns
///
/// Synthesized [`Package`] instance.
fn make_pkg(
    name: &str,
    code: &str,
    db: LinkedDatabase,
    streams: HashMap<String, Vec<u8>>,
) -> Package {
    let meta = PackageMetadata::new(name, "LibScript", ProductVersion::new(1, 0, 0), code);
    Package::new(
        meta,
        db,
        crate::database::summary_info::SummaryInfo::default(),
        streams,
    )
}

/// Verifies `MultiPackageTransactionManager` begin/join/nested/commit/rollback lifecycle and `InstallState` codes.
#[test]
fn test_multi_package_manager_lifecycle_and_states() -> Result<()> {
    crate::check!(MultiPackageTransactionManager::begin_transaction("").is_err());
    crate::check!(MultiPackageTransactionManager::begin_transaction("   ").is_err());

    let mut mgr = MultiPackageTransactionManager::begin_transaction("OpenEdX_Master_Transaction")?;
    crate::check_eq!(mgr.transaction_name(), "OpenEdX_Master_Transaction");
    crate::check_eq!(mgr.state(), Some(TransactionState::Active));
    mgr.join_transaction("Session_Child1")?;

    for (state, code, installed) in [
        (InstallState::Absent, 2, false),
        (InstallState::Default, 5, true),
        (InstallState::Local, 3, true),
        (InstallState::Source, 4, true),
        (InstallState::Advertised, 1, true),
        (InstallState::Broken, 0, false),
        (InstallState::Unknown, -1, false),
        (InstallState::InvalidArg, -2, false),
        (InstallState::BadConfiguration, -6, false),
    ] {
        crate::check_eq!(state.to_i32(), code);
        crate::check_eq!(state.is_installed(), installed);
    }

    let mysql_code = "{E0F45901-83B4-4B21-9B5A-01D38FE81001}";
    crate::check_eq!(mgr.query_product_state(mysql_code), InstallState::Absent);
    mgr.register_product(mysql_code, InstallState::Default);
    crate::check_eq!(mgr.query_product_state(mysql_code), InstallState::Default);

    crate::check_eq!(
        mgr.install_product_nested(
            mysql_code,
            r#"PROP_MYSQL_PORT=3306 ROOT_PASSWORD="secretPass" PREEXISTING=1"#,
        )?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        mgr.install_product_nested("embedded:libscript-redis.msi", "PROP_REDIS_PORT=6379")?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        mgr.install_product_nested(
            "Binary:{11111111-2222-3333-4444-555555555555}",
            "PROP_PORT=5432 BARE_FLAG PREEXISTING=0",
        )?,
        ERROR_SUCCESS
    );
    mgr.register_product("#hashed_pkg", InstallState::Default);
    crate::check_eq!(
        mgr.install_product_nested("#hashed_pkg", "PROP_PORT=5432")?,
        ERROR_SUCCESS
    );

    crate::check_eq!(mgr.chained_packages().len(), 4);
    mgr.worker_mut().register_service("LibScriptSvc");
    mgr.worker_mut().start_service("LibScriptSvc");
    crate::check!(
        mgr.worker().has_service("LibScriptSvc") && mgr.worker().is_service_running("LibScriptSvc")
    );

    crate::check_eq!(mgr.end_transaction(true)?, ERROR_SUCCESS);
    crate::check_eq!(mgr.state(), Some(TransactionState::Committed));
    crate::check!(mgr.join_transaction("Session_Late").is_err());
    crate::check!(mgr.install_product_nested("other.msi", "").is_err());
    crate::check!(mgr.end_transaction(true).is_err());

    let mut mgr_rb = MultiPackageTransactionManager::begin_transaction("Rollback_Test")?;
    crate::check_eq!(
        mgr_rb.install_product_nested("pkg1.msi", "PREEXISTING=1")?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        mgr_rb.install_product_nested("pkg2.msi", "")?,
        ERROR_SUCCESS
    );
    crate::check_eq!(mgr_rb.end_transaction(false)?, ERROR_INSTALL_FAILURE);
    crate::check_eq!(mgr_rb.state(), Some(TransactionState::RolledBack));
    crate::check!(mgr_rb
        .worker()
        .executed_actions()
        .contains(&"SkipRollbackPreexisting:pkg1.msi".to_string()));
    crate::check!(mgr_rb
        .worker()
        .executed_actions()
        .contains(&"RollbackPackage:pkg2.msi".to_string()));
    Ok(())
}

/// Verifies public property detection, command-line escaping/forwarding, and `ProductCode`/`UpgradeCode` pre-existing checks.
#[test]
fn test_multi_package_properties_and_preexisting_detection() -> Result<()> {
    for valid in [
        "PROP_MYSQL_PORT",
        "INSTALL_MYSQL",
        "ALLUSERS",
        "TARGETDIR",
        "PROP123",
    ] {
        crate::check!(MultiPackageTransactionManager::is_public_property(valid));
    }
    for invalid in ["", "ProductName", "installDir", "prop_lowercase"] {
        crate::check!(!MultiPackageTransactionManager::is_public_property(invalid));
    }

    let mut master_ctx = EvaluationContext::new();
    master_ctx.set_property("PROP_PORT", "3306");
    master_ctx.set_property("PROP_SECRET", "pass word with space");
    master_ctx.set_property("PROP_QUOTE", r#"quote"inside"#);
    master_ctx.set_property("private_prop", "ignored_value");

    let cmdline = MultiPackageTransactionManager::forward_public_properties(&master_ctx);
    crate::check!(cmdline.contains("PROP_PORT=3306"));
    crate::check!(cmdline.contains(r#"PROP_SECRET="pass word with space""#));
    let expected_quote = format!(r#"PROP_QUOTE="quote{}"inside""#, char::from(92u8));
    crate::check!(cmdline.contains(&expected_quote));
    crate::check!(!cmdline.contains("private_prop"));

    let mut child_ctx = EvaluationContext::new();
    MultiPackageTransactionManager::forward_properties_to_context(&master_ctx, &mut child_ctx);
    crate::check_eq!(child_ctx.get_property("PROP_PORT"), Some("3306"));
    crate::check_eq!(child_ctx.get_property("private_prop"), None);

    let mut mgr = MultiPackageTransactionManager::begin_transaction("StateTest")?;
    let code = "{E0F45901-83B4-4B21-9B5A-01D38FE81000}";
    mgr.register_product(code, InstallState::Default);
    crate::check_eq!(mgr.query_product_state(code), InstallState::Default);
    crate::check_eq!(
        mgr.query_product_state("e0f45901-83b4-4b21-9b5a-01d38fe81000"),
        InstallState::Default
    );
    crate::check!(mgr.is_product_installed(code));
    crate::check!(!mgr.is_product_installed("{99999999-9999-9999-9999-999999999999}"));

    let mut pkg_db = LinkedDatabase::new()?;
    pkg_db.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("OtherProp".to_string()),
            FieldValue::String("Val".to_string()),
        ]),
    );
    pkg_db.add_record(
        "Property",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    pkg_db.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("UpgradeCode".to_string()),
            FieldValue::String(code.to_string()),
        ]),
    );
    let pkg = make_pkg(
        "ChildTest",
        "{00000000-0000-0000-0000-000000000001}",
        pkg_db,
        HashMap::new(),
    );
    crate::check!(mgr.is_package_preexisting(&pkg));

    let pkg_direct = make_pkg("DirectPre", code, LinkedDatabase::new()?, HashMap::new());
    crate::check!(mgr.is_package_preexisting(&pkg_direct));

    let pkg_up_uninstalled = Package::builder()
        .product_name("UpPkg")
        .manufacturer("Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{11111111-2222-3333-4444-555555555555}")
        .upgrade_code("{99999999-9999-9999-9999-999999999999}")
        .build()?;
    crate::check!(!mgr.is_package_preexisting(&pkg_up_uninstalled));

    let committed: Transaction<Committed> = Transaction {
        database: LinkedDatabase::new()?,
        context: EvaluationContext::new(),
        cost_engine: DiskCostEngine::new(),
        install_script: InstallScript::new(),
        rollback_script: RollbackScript::new(),
        sequence_table: "InstallExecuteSequence".to_string(),
        embedded_cabinets: HashMap::new(),
        _state: PhantomData,
    };
    let rolled_back: Transaction<RolledBack> = Transaction {
        database: LinkedDatabase::new()?,
        context: EvaluationContext::new(),
        cost_engine: DiskCostEngine::new(),
        install_script: InstallScript::new(),
        rollback_script: RollbackScript::new(),
        sequence_table: "InstallExecuteSequence".to_string(),
        embedded_cabinets: HashMap::new(),
        _state: PhantomData,
    };
    crate::check_eq!(committed.return_code(), 0);
    crate::check_eq!(rolled_back.return_code(), 1603);
    Ok(())
}

/// Verifies `MsiEmbeddedChainer` reading, child package extraction from streams/`Binary`, and filesystem failure paths.
#[test]
fn test_embedded_chainer_reading_and_child_package_extraction() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("msi_chainer_ext_{}", std::process::id()));
    if temp_dir.exists() {
        fs::remove_dir_all(&temp_dir)?;
    }

    let mut db = LinkedDatabase::new()?;
    db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("Chainer1".to_string()),
            FieldValue::String("NOT Installed".to_string()),
            FieldValue::String("/quiet".to_string()),
            FieldValue::String("Bin_Chainer".to_string()),
            FieldValue::Long(1),
        ]),
    );
    for (name, val) in [
        (Some("child-binary.msi"), Some("BINARY_MSI_PAYLOAD")),
        (Some("ChildWithoutExt"), Some("BINARY_NO_EXT")),
        (Some("NullPayloadBinary"), None),
        (None, None),
    ] {
        db.add_record(
            "Binary",
            Record::with_fields(vec![
                name.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
                val.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
    }

    let mut streams = HashMap::new();
    streams.insert("libscript-mysql.msi".to_string(), b"STREAM_MYSQL".to_vec());
    streams.insert("#libscript-redis.msi".to_string(), b"STREAM_REDIS".to_vec());
    streams.insert(
        "Binary.prefixed.msi".to_string(),
        b"STREAM_BIN_PREFIX".to_vec(),
    );
    streams.insert("readme.txt".to_string(), b"IGNORE_TXT".to_vec());

    let master_pkg = make_pkg(
        "Master",
        "{11111111-1111-1111-1111-111111111111}",
        db,
        streams,
    );
    let chainers = MultiPackageTransactionManager::read_embedded_chainers(&master_pkg)?;
    crate::check_eq!(chainers.len(), 1);
    crate::check_eq!(crate::error::slice_get(&chainers, 0)?.chainer, "Chainer1");

    let mut mgr = MultiPackageTransactionManager::begin_transaction("ExtTest")?;
    let spool = temp_dir.join("spool");
    crate::check_eq!(
        fs::read(mgr.extract_child_package(&master_pkg, "libscript-mysql.msi", &spool)?)?,
        b"STREAM_MYSQL"
    );
    crate::check_eq!(
        fs::read(mgr.extract_child_package(&master_pkg, "#libscript-redis.msi", &spool)?)?,
        b"STREAM_REDIS"
    );
    crate::check_eq!(
        fs::read(mgr.extract_child_package(&master_pkg, "prefixed.msi", &spool)?)?,
        b"STREAM_BIN_PREFIX"
    );
    crate::check_eq!(
        fs::read(mgr.extract_child_package(&master_pkg, "child-binary.msi", &spool)?)?,
        b"BINARY_MSI_PAYLOAD"
    );
    crate::check_eq!(
        fs::read(mgr.extract_child_package(&master_pkg, "#ChildWithoutExt", &spool)?)?,
        b"BINARY_NO_EXT"
    );
    crate::check!(mgr
        .extract_child_package(&master_pkg, "NullPayloadBinary", &spool)
        .is_err());
    crate::check!(mgr
        .extract_child_package(&master_pkg, "non-existent.msi", &spool)
        .is_err());

    let extracted_all = mgr.extract_all_child_packages(&master_pkg, &spool)?;
    crate::check_eq!(extracted_all.len(), 4);

    verify_chainer_extraction_error_branches(&mut mgr, &master_pkg, &temp_dir)?;
    fs::remove_dir_all(&temp_dir)?;
    Ok(())
}

/// Verifies invalid `MsiEmbeddedChainer` rows and blocked spool directory write errors.
///
/// # Arguments
///
/// * `mgr` - Active [`MultiPackageTransactionManager`].
/// * `master_pkg` - Master [`Package`] fixture with streams and binaries.
/// * `temp_dir` - Temporary root directory for creating blocker files/directories.
///
/// # Returns
///
/// `Ok(())` when all expected extraction errors are returned.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] on unexpected setup I/O errors.
fn verify_chainer_extraction_error_branches(
    mgr: &mut MultiPackageTransactionManager,
    master_pkg: &Package,
    temp_dir: &Path,
) -> Result<()> {
    let mut bad_db = LinkedDatabase::new()?;
    bad_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![FieldValue::Null]),
    );
    let bad_pkg = Package::from_database(bad_db, HashMap::new());
    crate::check!(MultiPackageTransactionManager::read_embedded_chainers(&bad_pkg).is_err());

    let blocker = temp_dir.join("blocker_file");
    fs::write(&blocker, b"blocker")?;
    let forbidden_spool = blocker.join("sub");
    crate::check!(mgr
        .extract_child_package(master_pkg, "child-binary.msi", &forbidden_spool)
        .is_err());
    crate::check!(mgr
        .extract_all_child_packages(master_pkg, &forbidden_spool)
        .is_err());

    let mut bin_only_db = LinkedDatabase::new()?;
    bin_only_db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("OnlyBin.msi".to_string()),
            FieldValue::String("data".to_string()),
        ]),
    );
    let bin_only_pkg = Package::from_database(bin_only_db, HashMap::new());
    crate::check!(mgr
        .extract_all_child_packages(&bin_only_pkg, &forbidden_spool)
        .is_err());

    let conflict_spool = temp_dir.join("conflict_spool");
    fs::create_dir_all(conflict_spool.join("child-binary.msi"))?;
    crate::check!(mgr
        .extract_child_package(master_pkg, "child-binary.msi", &conflict_spool)
        .is_err());

    let mut dup_db = LinkedDatabase::new()?;
    dup_db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("dup.msi".to_string()),
            FieldValue::Stream(crate::database::StringPoolId::new(1)),
        ]),
    );
    let mut dup_streams = HashMap::new();
    dup_streams.insert("dup.msi".to_string(), b"stream_bytes".to_vec());
    dup_streams.insert("Binary.dup.msi".to_string(), b"stream_bytes".to_vec());
    let dup_pkg = Package::from_database(dup_db, dup_streams);
    let dup_spool = temp_dir.join("dup_spool");
    let dup_map = mgr.extract_all_child_packages(&dup_pkg, &dup_spool)?;
    crate::check!(dup_map.contains_key("dup.msi"));
    Ok(())
}

/// Verifies `install_child_package` and `install_child_package_from_path` across success, skip, and failure branches.
#[test]
fn test_child_package_installation_and_failure_branches() -> Result<()> {
    let dummy_pkg = make_pkg(
        "Dummy",
        "{00000000-0000-0000-0000-000000000000}",
        LinkedDatabase::new()?,
        HashMap::new(),
    );
    crate::check!(MultiPackageTransactionManager::default()
        .install_child_package(&dummy_pkg, "")
        .is_err());

    let mut mgr = MultiPackageTransactionManager::begin_transaction("ChildInstallTest")?;
    let pre_code = "{E0F45901-83B4-4B21-9B5A-01D38FE81001}";
    mgr.register_product(pre_code, InstallState::Default);
    let pkg_pre = make_pkg("PrePkg", pre_code, LinkedDatabase::new()?, HashMap::new());
    crate::check_eq!(mgr.install_child_package(&pkg_pre, "")?, ERROR_SUCCESS);
    crate::check!(crate::error::slice_get(mgr.chained_packages(), 0)?.preexisting);

    let pkg_skip = make_pkg(
        "SkipPkg",
        "{00000000-0000-0000-0000-000000000002}",
        LinkedDatabase::new()?,
        HashMap::new(),
    );
    crate::check_eq!(
        mgr.install_child_package(&pkg_skip, "INSTALL_OPTIONAL=0")?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        mgr.install_child_package(&pkg_skip, "INSTALL_APP=false BARE_TOKEN")?,
        ERROR_SUCCESS
    );
    crate::check_eq!(
        mgr.install_child_package(&pkg_skip, "PREEXISTING=1")?,
        ERROR_SUCCESS
    );

    let mut db_ok = create_test_database()?;
    db_ok.add_record(
        "Property",
        Record::with_fields(vec![
            FieldValue::String("ChildProp".to_string()),
            FieldValue::String("ChildVal".to_string()),
        ]),
    );
    db_ok.add_record(
        "Property",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    db_ok.add_record(
        "LaunchCondition",
        Record::with_fields(vec![
            FieldValue::String("1 = 1".to_string()),
            FieldValue::String("Condition ok".to_string()),
        ]),
    );
    db_ok.add_record(
        "LaunchCondition",
        Record::with_fields(vec![FieldValue::Null, FieldValue::Null]),
    );
    let pkg_ok = make_pkg(
        "OkPkg",
        "{00000000-0000-0000-0000-000000000004}",
        db_ok,
        HashMap::new(),
    );
    crate::check_eq!(
        mgr.install_child_package(&pkg_ok, "PROP_TEST=val")?,
        ERROR_SUCCESS
    );
    crate::check!(crate::error::slice_get(mgr.chained_packages(), 4)?
        .rollback_script
        .is_some());

    verify_child_package_error_modes(&mut mgr, &pkg_ok)?;
    Ok(())
}

/// Verifies child package launch condition, prepare, execute, commit, and disk-open failures.
///
/// # Arguments
///
/// * `mgr` - Active [`MultiPackageTransactionManager`].
/// * `valid_pkg` - Valid [`Package`] fixture containing `MyCustomAction`.
///
/// # Returns
///
/// `Ok(())` when every error branch returns `Err`.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] on unexpected fixture creation failure.
fn verify_child_package_error_modes(
    mgr: &mut MultiPackageTransactionManager,
    valid_pkg: &Package,
) -> Result<()> {
    for (cond, desc) in [
        (
            "NOT Installed AND REQUIRED_PROP",
            Some("REQUIRED_PROP must be set"),
        ),
        ("1 = 0", None),
        ("( == )", Some("Syntax error")),
    ] {
        let mut db_lc = LinkedDatabase::new()?;
        db_lc.add_record(
            "LaunchCondition",
            Record::with_fields(vec![
                FieldValue::String(cond.to_string()),
                desc.map_or(FieldValue::Null, |s| FieldValue::String(s.to_string())),
            ]),
        );
        let pkg_lc = Package::from_database(db_lc, HashMap::new());
        crate::check!(mgr.install_child_package(&pkg_lc, "").is_err());
    }

    let mut bad_ca_db = LinkedDatabase::new()?;
    bad_ca_db.add_record(
        "CustomAction",
        Record::with_fields(vec![
            FieldValue::String("FailCA".to_string()),
            FieldValue::Short(19),
            FieldValue::String(String::new()),
            FieldValue::String("[UNCLOSED".to_string()),
            FieldValue::Null,
        ]),
    );
    bad_ca_db.add_record(
        "InstallExecuteSequence",
        Record::with_fields(vec![
            FieldValue::String("FailCA".to_string()),
            FieldValue::Null,
            FieldValue::Short(10),
        ]),
    );
    let bad_ca_pkg = Package::from_database(bad_ca_db, HashMap::new());
    crate::check!(mgr.install_child_package(&bad_ca_pkg, "").is_err());

    mgr.worker_mut().simulate_failure_at("MyCustomAction");
    crate::check!(mgr
        .install_child_package(valid_pkg, "INSTALL_MODE=FULL")
        .is_err());

    let temp_q = std::env::temp_dir().join(format!("child_q_{}", std::process::id()));
    fs::write(&temp_q, b"file_blocking_remove_dir_all")?;
    let mut mgr_commit_fail = MultiPackageTransactionManager::begin_transaction("ChildCommitFail")?;
    *mgr_commit_fail.worker_mut() = WorkerContext::new().with_live_executor(
        crate::execution::worker::LiveWorkerExecutor::new(&temp_q, "child_q"),
    );
    let empty_pkg = Package::from_database(LinkedDatabase::new()?, HashMap::new());
    crate::check!(mgr_commit_fail
        .install_child_package(&empty_pkg, "")
        .is_err());
    fs::remove_file(&temp_q)?;

    crate::check!(mgr
        .install_child_package_from_path("/nonexistent_path/child.msi", "")
        .is_err());
    let temp_bad = std::env::temp_dir().join(format!("bad_child_{}.msi", std::process::id()));
    bad_ca_pkg.save(&temp_bad)?;
    crate::check!(mgr.install_child_package_from_path(&temp_bad, "").is_err());
    fs::remove_file(&temp_bad)?;
    Ok(())
}

/// Verifies `orchestrate_child_packages` and `orchestrate_master_package` including cascading rollback.
#[test]
fn test_cascading_rollback_and_master_orchestrator() -> Result<()> {
    let mut mgr = MultiPackageTransactionManager::begin_transaction("CascadeTest")?;
    let pkg_mysql = make_pkg(
        "MySQL",
        "{E0F45901-83B4-4B21-9B5A-01D38FE81001}",
        create_test_database()?,
        HashMap::new(),
    );
    let redis_code = "{E0F45901-83B4-4B21-9B5A-01D38FE81002}";
    let pkg_redis = make_pkg("Redis", redis_code, LinkedDatabase::new()?, HashMap::new());
    mgr.register_product(redis_code, InstallState::Default);

    let mut db_fail = LinkedDatabase::new()?;
    db_fail.add_record(
        "LaunchCondition",
        Record::with_fields(vec![
            FieldValue::String("1 = 0".to_string()),
            FieldValue::String("Simulated failure in Core".to_string()),
        ]),
    );
    let pkg_core = make_pkg(
        "OpenEdXCore",
        "{E0F45901-83B4-4B21-9B5A-01D38FE81003}",
        db_fail,
        HashMap::new(),
    );

    let mut pub_ctx = EvaluationContext::new();
    pub_ctx.set_property("PROP_MYSQL_PORT", "3307");
    let children = [(&pkg_mysql, None), (&pkg_redis, None), (&pkg_core, None)];
    crate::check!(mgr.orchestrate_child_packages(&children, &pub_ctx).is_err());
    crate::check_eq!(mgr.state(), Some(TransactionState::RolledBack));
    let actions = mgr.worker().executed_actions();
    crate::check!(actions.contains(&"RollbackPackage:MySQL".to_string()));
    crate::check!(actions.contains(&"SkipRollbackPreexisting:Redis".to_string()));

    let empty_ctx = EvaluationContext::new();
    for (name, ctx, args) in [
        ("ChainEmpty", &empty_ctx, Some("EXTRA_ARG=1")),
        ("ChainWS", &empty_ctx, Some("   ")),
        ("ChainPub", &pub_ctx, Some("EXTRA_ARG=2")),
    ] {
        let mut m = MultiPackageTransactionManager::begin_transaction(name)?;
        crate::check_eq!(
            m.orchestrate_child_packages(&[(&pkg_mysql, args)], ctx)?,
            ERROR_SUCCESS
        );
    }

    verify_master_package_orchestration(&pub_ctx, &empty_ctx)?;
    Ok(())
}

/// Verifies `orchestrate_master_package` across condition skipping, disk/extracted/nested children, and error paths.
///
/// # Arguments
///
/// * `pub_ctx` - Master [`EvaluationContext`] with public properties.
/// * `empty_ctx` - Empty [`EvaluationContext`].
///
/// # Returns
///
/// `Ok(())` when all master orchestration paths behave as expected.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] on unexpected package/I/O setup failure.
fn verify_master_package_orchestration(
    pub_ctx: &EvaluationContext,
    empty_ctx: &EvaluationContext,
) -> Result<()> {
    let temp_spool = std::env::temp_dir().join(format!("spool_master_{}", std::process::id()));
    if temp_spool.exists() {
        fs::remove_dir_all(&temp_spool)?;
    }
    fs::create_dir_all(&temp_spool)?;

    let mut skip_db = LinkedDatabase::new()?;
    skip_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("SkipChainer".to_string()),
            FieldValue::String("SHOULD_RUN = 1".to_string()),
            FieldValue::String("/quiet".to_string()),
            FieldValue::String("BinKey".to_string()),
            FieldValue::Long(1),
        ]),
    );
    let skip_pkg = Package::from_database(skip_db, HashMap::new());
    let mut skip_ctx = EvaluationContext::new();
    skip_ctx.set_property("SHOULD_RUN", "0");
    let mut mgr_skip = MultiPackageTransactionManager::begin_transaction("MasterSkip")?;
    crate::check_eq!(
        mgr_skip.orchestrate_master_package(&skip_pkg, &skip_ctx, &temp_spool, &[])?,
        ERROR_SUCCESS
    );

    let disk_pkg = Package::builder()
        .product_name("DiskChild")
        .manufacturer("Vendor")
        .version(ProductVersion::new(1, 0, 0))
        .product_code("{CCCCCCC1-2222-3333-4444-555555555555}")
        .build()?;
    let disk_file = temp_spool.join("child_on_disk.msi");
    disk_pkg.save(&disk_file)?;
    let disk_str = disk_file.to_string_lossy().to_string();

    let mut master_db = LinkedDatabase::new()?;
    for (id, cond, seq) in [("ChainerTrue", Some("1 = 1"), 1), ("ChainerNull", None, 2)] {
        master_db.add_record(
            "MsiEmbeddedChainer",
            Record::with_fields(vec![
                FieldValue::String(id.to_string()),
                cond.map_or(FieldValue::Null, |c| FieldValue::String(c.to_string())),
                FieldValue::String("/quiet".to_string()),
                FieldValue::String("BinKey".to_string()),
                FieldValue::Long(seq),
            ]),
        );
    }
    let mut streams = HashMap::new();
    streams.insert("embedded_child.msi".to_string(), disk_pkg.to_bytes()?);
    let master_pkg = Package::from_database(master_db, streams);

    let mut mgr1 = MultiPackageTransactionManager::begin_transaction("MasterPub")?;
    crate::check_eq!(
        mgr1.orchestrate_master_package(
            &master_pkg,
            pub_ctx,
            &temp_spool,
            &[
                ("embedded_child.msi", None),
                (&disk_str, Some("CHILD_PROP=Val2")),
                ("VirtualNestedPkg", Some("   ")),
            ],
        )?,
        ERROR_SUCCESS
    );

    let mut mgr2 = MultiPackageTransactionManager::begin_transaction("MasterEmpty")?;
    crate::check_eq!(
        mgr2.orchestrate_master_package(
            &master_pkg,
            empty_ctx,
            &temp_spool,
            &[(&disk_str, Some("CHILD_PROP=Val3"))],
        )?,
        ERROR_SUCCESS
    );

    verify_master_orchestration_errors(&temp_spool, empty_ctx)?;
    fs::remove_dir_all(&temp_spool)?;
    Ok(())
}

/// Verifies `orchestrate_master_package` error branches (bad row, bad condition, blocked spool, corrupt disk MSI).
///
/// # Arguments
///
/// * `temp_spool` - Temporary directory for creating corrupt/blocker files.
/// * `empty_ctx` - Empty [`EvaluationContext`].
///
/// # Returns
///
/// `Ok(())` when all invalid master orchestration inputs fail cleanly.
///
/// # Errors
///
/// Returns [`crate::error::MsiError`] on unexpected file setup failure.
fn verify_master_orchestration_errors(
    temp_spool: &Path,
    empty_ctx: &EvaluationContext,
) -> Result<()> {
    let mut bad_row_db = LinkedDatabase::new()?;
    bad_row_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![FieldValue::Null]),
    );
    let bad_row_pkg = Package::from_database(bad_row_db, HashMap::new());
    let mut mgr = MultiPackageTransactionManager::begin_transaction("ErrMaster1")?;
    crate::check!(mgr
        .orchestrate_master_package(&bad_row_pkg, empty_ctx, temp_spool, &[])
        .is_err());

    let mut bad_cond_db = LinkedDatabase::new()?;
    bad_cond_db.add_record(
        "MsiEmbeddedChainer",
        Record::with_fields(vec![
            FieldValue::String("ChainerBad".to_string()),
            FieldValue::String("( == )".to_string()),
            FieldValue::Null,
            FieldValue::String("BinKey".to_string()),
            FieldValue::Short(1),
        ]),
    );
    let bad_cond_pkg = Package::from_database(bad_cond_db, HashMap::new());
    crate::check!(mgr
        .orchestrate_master_package(&bad_cond_pkg, empty_ctx, temp_spool, &[])
        .is_err());

    let mut ext_err_db = LinkedDatabase::new()?;
    ext_err_db.add_record(
        "Binary",
        Record::with_fields(vec![
            FieldValue::String("Child.msi".to_string()),
            FieldValue::String("data".to_string()),
        ]),
    );
    let ext_err_pkg = Package::from_database(ext_err_db, HashMap::new());
    let blocker = temp_spool.join("blocker");
    fs::write(&blocker, b"blocker")?;
    crate::check!(mgr
        .orchestrate_master_package(&ext_err_pkg, empty_ctx, &blocker.join("sub"), &[])
        .is_err());

    let corrupt_msi = temp_spool.join("corrupt.msi");
    fs::write(&corrupt_msi, b"not a valid msi")?;
    let corrupt_str = corrupt_msi.to_string_lossy().to_string();
    let empty_master = Package::from_database(LinkedDatabase::new()?, HashMap::new());
    crate::check!(mgr
        .orchestrate_master_package(
            &empty_master,
            empty_ctx,
            temp_spool,
            &[(&corrupt_str, None)]
        )
        .is_err());
    Ok(())
}
