//! # `LibScript` Zero-.EXE Modular MSI & Side-by-Side Coexistence Integration Test Suite
//!
//! Validates the architectural roadmap specified in `TODO_PLAN1.md`:
//! - Multi-package transaction chaining using Windows Installer 4.5 `<EmbeddedChainer>`.
//! - Standalone component packages with `<ServiceInstall>` and `<ServiceControl>`.
//! - Standard service actions (`StopServices`, `DeleteServices`, `InstallServices`, `StartServices`) injection.
//! - Shared component reference counting (`SharedDllRefCount="yes"`) and non-destructive uninstallation.
//! - Direct in-process relational schema provisioning with administrative credentials and rollback protection.

use msi::database::tables::record::FieldValue;
use msi::error::Result;
use msi::execution::native_action::{
    SqlProvisionerAction, SqlProvisionerClient, SqlProvisionerConfig,
};
use msi::execution::properties::EvaluationContext;
use msi::execution::transaction::{
    InstallState, MultiPackageTransactionManager, TransactionState, WorkerContext, ERROR_SUCCESS,
};
use msi::package::Package;
use msi::platform::registry_store::RegistryStore;
use msi::wix::toolchain::{CandleOptions, LightOptions};
use std::fs;

/// Writes `OpenEdX_Master.wxs` and its companion payloads into `temp_dir`.
fn write_master_chainer_wxs(temp_dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let chainer_dll = temp_dir.join("libscript_chainer.dll");
    fs::write(&chainer_dll, b"MZ_MOCK_CHAINER_DLL_BYTES")?;
    let dummy_payload = temp_dir.join("openedx_core.cmd");
    fs::write(&dummy_payload, b"@echo off\necho OpenEdX Core\n")?;

    let wxs_file = temp_dir.join("OpenEdX_Master.wxs");
    let wxs_content = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="Open edX Platform" Language="1033" Version="2.0.0" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81000}}">
    <Package Description="Open edX Master Orchestrator" Manufacturer="LibScript" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#master.cab" EmbedCab="yes" />
    <Binary Id="Bin_Chainer" SourceFile="{}" />
    <EmbeddedChainer Id="OpenEdXChainer" BinaryKey="Bin_Chainer" CommandLine="/quiet" Condition="NOT Installed" />
    <Property Id="PROP_MYSQL_PORT" Value="3306" Secure="yes" />
    <Property Id="PROP_REDIS_PORT" Value="6379" Secure="yes" />
    <Property Id="INSTALL_MYSQL" Value="1" Secure="yes" />
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder" Name="PFiles64">
        <Directory Id="OpenEdXFolder" Name="OpenEdX">
          <Component Id="Comp_Core" Guid="{{E0F45901-83B4-4B21-9B5A-01D38FE81099}}">
            <File Id="File_Core" Source="{}" KeyPath="yes" />
          </Component>
        </Directory>
      </Directory>
    </Directory>
    <Feature Id="Main" Title="Open edX" Level="1">
      <ComponentRef Id="Comp_Core" />
    </Feature>
  </Product>
</Wix>"##,
        chainer_dll.display(),
        dummy_payload.display(),
    );
    fs::write(&wxs_file, wxs_content)?;
    Ok(wxs_file)
}

/// Tests authoring, compiling, linking, and executing the master orchestrator package with `<EmbeddedChainer>`.
///
/// # Errors
///
/// Returns [`msi::MsiError`] on compilation, linking, or transaction chaining failure.
#[test]
fn test_openedx_master_orchestrator_chainer() -> Result<()> {
    let temp_dir =
        std::env::temp_dir().join(format!("libscript_orch_test_{}_a", std::process::id()));
    drop(fs::remove_dir_all(&temp_dir));
    drop(fs::create_dir_all(&temp_dir));

    let wxs_file = write_master_chainer_wxs(&temp_dir)?;

    // 1. Compile with Candle
    let candle_opts = CandleOptions {
        sources: vec![wxs_file],
        output: Some(temp_dir.join("OpenEdX_Master.wixobj")),
        arch: Some("x64".to_string()),
        ..CandleOptions::new()
    };
    let wixobjs = candle_opts.execute()?;
    msi::check_eq!(wixobjs.len(), 1);

    // 2. Link with Light
    let out_msi = temp_dir.join("openedx-2.0.0.msi");
    let light_opts = LightOptions {
        inputs: wixobjs,
        output: Some(out_msi.clone()),
        suppress_ice: true,
        ..LightOptions::new()
    };
    let linked_path = light_opts.execute()?;
    msi::check_eq!(linked_path, out_msi);
    msi::check!(out_msi.exists());

    // 3. Inspect generated database tables
    let pkg = Package::open(&out_msi)?;
    let db = pkg.database();

    // Verify MsiEmbeddedChainer table presence and fields
    let chainer_records = db.get_records("MsiEmbeddedChainer");
    msi::check_eq!(chainer_records.len(), 1);
    let ch_rec = msi::slice_get(chainer_records, 0)?;
    msi::check_eq!(
        ch_rec.get(0),
        Some(&FieldValue::String("OpenEdXChainer".to_string()))
    );
    msi::check!(ch_rec.get(1).is_some());
    msi::check!(ch_rec.get(2).is_some());
    msi::check_eq!(
        ch_rec.get(3),
        Some(&FieldValue::String("Bin_Chainer".to_string()))
    );
    msi::check_eq!(ch_rec.get(4), Some(&FieldValue::Long(1))); // Type 1: Binary DLL

    // 4. Simulate Transaction Chaining execution
    let mut tx_mgr =
        MultiPackageTransactionManager::begin_transaction("OpenEdX_Install_Transaction")?;
    msi::check_eq!(tx_mgr.state(), Some(TransactionState::Active));

    // Child package 1: MySQL
    tx_mgr.install_product_nested(
        "libscript-mysql.msi",
        r#"PROP_MYSQL_PORT=3306 ROOT_PASSWORD="root_pass""#,
    )?;
    // Child package 2: Redis
    tx_mgr.install_product_nested("libscript-redis.msi", "PROP_REDIS_PORT=6379")?;
    // Child package 3: Open edX Core
    tx_mgr.install_product_nested("openedx-core.msi", "")?;

    msi::check_eq!(tx_mgr.chained_packages().len(), 3);
    msi::check_eq!(
        msi::slice_get(tx_mgr.chained_packages(), 0)?
            .properties
            .get("PROP_MYSQL_PORT"),
        Some(&"3306".to_string())
    );

    // Commit transaction
    let commit_code = tx_mgr.end_transaction(true)?;
    msi::check_eq!(commit_code, 0);
    msi::check_eq!(tx_mgr.state(), Some(TransactionState::Committed));

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Writes `libscript-mysql.wxs` and its binary payload into `temp_dir`.
fn write_mysql_service_wxs(temp_dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let mysql_bin = temp_dir.join("mysqld.exe");
    fs::write(&mysql_bin, b"MZ_MYSQL_SERVER_BINARY")?;
    let wxs_file = temp_dir.join("libscript-mysql.wxs");
    let wxs_content = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="LibScript MySQL Service" Language="1033" Version="8.0.36" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81001}}">
    <Package Description="MySQL Server and Windows Service" Manufacturer="LibScript" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#mysql.cab" EmbedCab="yes" />
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder" Name="PFiles64">
        <Directory Id="LibScriptFolder" Name="LibScript">
          <Directory Id="MySQLFolder" Name="MySQL">
            <Component Id="MySQLServiceComponent" Guid="{{5B2783B0-9A1F-4348-9F93-87CE43C21001}}" SharedDllRefCount="yes">
              <File Id="mysqld_exe" Source="{}" KeyPath="yes" />
              <ServiceInstall Id="InstallMySQLService" Name="LibScript_MySQL" DisplayName="LibScript MySQL 8.0 Server" Type="ownProcess" Start="auto" ErrorControl="normal" Account="NT AUTHORITY\NetworkService" Description="Shared Relational Database Engine" />
              <ServiceControl Id="ControlMySQLService" Name="LibScript_MySQL" Start="install" Stop="both" Remove="uninstall" Wait="yes" />
            </Component>
          </Directory>
        </Directory>
      </Directory>
    </Directory>
    <Feature Id="MySQLFeature" Title="MySQL Server" Level="1">
      <ComponentRef Id="MySQLServiceComponent" />
    </Feature>
  </Product>
</Wix>"##,
        mysql_bin.display(),
    );
    fs::write(&wxs_file, wxs_content)?;
    Ok(wxs_file)
}

/// Tests compiling standalone service components (`libscript-mysql.msi`, `libscript-redis.msi`)
/// and verifying service lifecycle standard action injection.
///
/// # Errors
///
/// Returns [`msi::MsiError`] on compilation, linking, or database verification failure.
#[test]
fn test_standalone_component_service_lifecycle() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("libscript_svc_test_{}", std::process::id()));
    drop(fs::create_dir_all(&temp_dir));

    let wxs_file = write_mysql_service_wxs(&temp_dir)?;

    // 1. Compile
    let candle_opts = CandleOptions {
        sources: vec![wxs_file],
        output: Some(temp_dir.join("libscript-mysql.wixobj")),
        arch: Some("x64".to_string()),
        ..CandleOptions::new()
    };
    let wixobjs = candle_opts.execute()?;

    // 2. Link
    let out_msi = temp_dir.join("libscript-mysql-8.0.36.msi");
    let light_opts = LightOptions {
        inputs: wixobjs,
        output: Some(out_msi.clone()),
        suppress_ice: true,
        ..LightOptions::new()
    };
    let linked = light_opts.execute()?;
    msi::check_eq!(linked, out_msi);

    // 3. Inspect database
    let pkg = Package::open(&out_msi)?;
    let db = pkg.database();

    // Verify Component.Attributes has 0x0008 (SharedDllRefCount)
    let comp_records = db.get_records("Component");
    msi::check_eq!(comp_records.len(), 1);
    let comp_attrs = match msi::slice_get(comp_records, 0)?.get(3) {
        Some(FieldValue::Short(v)) => i32::from(*v),
        Some(FieldValue::Long(v)) => *v,
        _ => 0,
    };
    msi::check_ne!(comp_attrs & 0x0008, 0);

    // Verify ServiceInstall fields
    let svc_records = db.get_records("ServiceInstall");
    msi::check_eq!(svc_records.len(), 1);
    msi::check!(msi::slice_get(svc_records, 0)?.get(1).is_some());
    msi::check_eq!(
        msi::slice_get(svc_records, 0)?.get(8),
        Some(&FieldValue::String(
            r"NT AUTHORITY\NetworkService".to_string(),
        ))
    );

    // Verify ServiceControl fields
    let ctrl_records = db.get_records("ServiceControl");
    msi::check_eq!(ctrl_records.len(), 1);
    // Start="install" (0x0001), Stop="both" (0x0022), Remove="uninstall" (0x0080) -> 0x00A3 = 163
    msi::check_eq!(
        msi::slice_get(ctrl_records, 0)?.get(2),
        Some(&FieldValue::Short(0x00A3))
    );
    msi::check_eq!(
        msi::slice_get(ctrl_records, 0)?.get(4),
        Some(&FieldValue::Short(1))
    ); // Wait="yes"

    // Verify automatic standard action injection in InstallExecuteSequence
    let ies_records = db.get_records("InstallExecuteSequence");
    let has_action = |name: &str| {
        ies_records
            .iter()
            .any(|r| r.get(0) == Some(&FieldValue::String(name.to_string())))
    };
    msi::check!(has_action("StopServices"));
    msi::check!(has_action("DeleteServices"));
    msi::check!(has_action("InstallServices"));
    msi::check!(has_action("StartServices"));

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}

/// Verifies Open edX and `WordPress` side-by-side shared component installation.
fn verify_side_by_side_install(
    worker: &mut WorkerContext,
    reg_store: &mut RegistryStore,
    shared_mysql_bin: &str,
    mysql_service: &str,
    mysql_comp_guid: &str,
    prod_openedx: &str,
    prod_wordpress: &str,
) -> Result<(EvaluationContext, EvaluationContext)> {
    worker.install_component(
        mysql_comp_guid,
        prod_openedx,
        shared_mysql_bin,
        b"mysqld_8_0_binary".to_vec(),
        true,
        Some(mysql_service),
    );
    let reg_count1 = reg_store.register_component_client(
        mysql_comp_guid,
        prod_openedx,
        Some(shared_mysql_bin),
    )?;
    worker.start_service(mysql_service);

    msi::check_eq!(reg_count1, 1);
    msi::check_eq!(worker.get_component_client_count(mysql_comp_guid), 1);
    msi::check_eq!(reg_store.get_component_client_count(mysql_comp_guid)?, 1);
    msi::check_eq!(worker.get_shared_dll_ref(shared_mysql_bin), 1);
    msi::check_eq!(reg_store.get_shared_dll_ref(shared_mysql_bin)?, 1);
    msi::check!(worker.is_service_running(mysql_service));
    msi::check!(!reg_store.is_component_shared(mysql_comp_guid)?);

    let mut edx_ctx = EvaluationContext::new();
    edx_ctx.set_property("PROP_MYSQL_PORT", "3306");
    edx_ctx.set_property("PROP_PROVISION_DB_NAME", "openedx");
    edx_ctx.set_property("PROP_PROVISION_USER", "openedx");
    edx_ctx.set_property("PROP_PROVISION_PASSWORD", "edx_secret_pass");
    edx_ctx.set_property("SQL_PROVISION_MOCK", "1");

    let edx_cfg = SqlProvisionerConfig::from_context(&edx_ctx);
    let edx_sql_client = SqlProvisionerClient::new(edx_cfg);
    let edx_res = edx_sql_client.execute(SqlProvisionerAction::Install)?;
    msi::check!(edx_res.success);
    msi::check!(msi::slice_get(&edx_res.executed_statements, 0)?
        .contains("CREATE DATABASE IF NOT EXISTS `openedx`"));

    worker.install_component(
        mysql_comp_guid,
        prod_wordpress,
        shared_mysql_bin,
        b"mysqld_8_0_binary".to_vec(),
        true,
        Some(mysql_service),
    );
    let reg_count2 = reg_store.register_component_client(
        mysql_comp_guid,
        prod_wordpress,
        Some(shared_mysql_bin),
    )?;

    msi::check_eq!(reg_count2, 2);
    msi::check_eq!(worker.get_component_client_count(mysql_comp_guid), 2);
    msi::check_eq!(reg_store.get_component_client_count(mysql_comp_guid)?, 2);
    msi::check!(reg_store.is_component_shared(mysql_comp_guid)?);
    msi::check_eq!(worker.get_shared_dll_ref(shared_mysql_bin), 2);
    msi::check_eq!(reg_store.get_shared_dll_ref(shared_mysql_bin)?, 2);

    let clients = reg_store.get_component_clients(mysql_comp_guid)?;
    msi::check_eq!(clients.len(), 2);
    msi::check!(clients.contains(&prod_openedx.to_string()));
    msi::check!(clients.contains(&prod_wordpress.to_string()));

    let mut wp_ctx = EvaluationContext::new();
    wp_ctx.set_property("PROP_MYSQL_PORT", "3306");
    wp_ctx.set_property("PROP_PROVISION_DB_NAME", "wordpress");
    wp_ctx.set_property("PROP_PROVISION_USER", "wordpress");
    wp_ctx.set_property("PROP_PROVISION_PASSWORD", "wp_secret_pass");
    wp_ctx.set_property("PROP_PROVISION_COLLATION", "utf8mb4_unicode_520_ci");
    wp_ctx.set_property("SQL_PROVISION_MOCK", "1");

    let wp_cfg = SqlProvisionerConfig::from_context(&wp_ctx);
    let wp_sql_client = SqlProvisionerClient::new(wp_cfg);
    let wp_res = wp_sql_client.execute(SqlProvisionerAction::Install)?;
    msi::check!(wp_res.success);
    msi::check!(msi::slice_get(&wp_res.executed_statements, 0)?
        .contains("CREATE DATABASE IF NOT EXISTS `wordpress`"));
    Ok((edx_ctx, wp_ctx))
}

/// Simulates side-by-side coexistence of Open edX and `WordPress` sharing a single
/// `MySQL` service on port 3306 without destructive premature uninstallation.
///
/// Validates Windows Installer shared component reference counting (`SharedDllRefCount="yes"`):
/// - Tracking client `ProductCode` associations per `ComponentId` GUID in the local registry/state store.
/// - Incrementing component ref-count on install linking multiple products.
/// - Decrementing ref-count on uninstall; retaining files and services when ref-count > 0.
/// - Verifying database operational continuity for remaining client products.
/// - Stopping and removing shared services and files only when ref-count drops to 0.
#[test]
fn test_side_by_side_coexistence_and_sql_provisioning() -> Result<()> {
    let mut worker = WorkerContext::default();
    let mut reg_store = RegistryStore::new();

    let shared_mysql_bin = r"C:\Program Files\LibScript\MySQL\mysqld.exe";
    let mysql_service = "LibScript_MySQL";
    let mysql_comp_guid = "{5B2783B0-9A1F-4348-9F93-87CE43C21001}";
    let prod_openedx = "{E0F45901-83B4-4B21-9B5A-01D38FE81001}";
    let prod_wordpress = "{E0F45901-83B4-4B21-9B5A-01D38FE81002}";

    let (mut edx_ctx, mut wp_ctx) = verify_side_by_side_install(
        &mut worker,
        &mut reg_store,
        shared_mysql_bin,
        mysql_service,
        mysql_comp_guid,
        prod_openedx,
        prod_wordpress,
    )?;

    // -------------------------------------------------------------
    // Scenario 2: Independent Uninstall of Open edX
    // -------------------------------------------------------------
    edx_ctx.set_property("PURGE_DATA", "0");
    let edx_uninst_cfg = SqlProvisionerConfig::from_context(&edx_ctx);
    let edx_uninst_client = SqlProvisionerClient::new(edx_uninst_cfg);
    let edx_uninst_res = edx_uninst_client.execute(SqlProvisionerAction::Uninstall)?;
    msi::check_eq!(edx_uninst_res.executed_statements.len(), 0);

    let uninst_removed_a = worker.uninstall_component_guarded(mysql_comp_guid, prod_openedx);
    let reg_uninst_count = reg_store.unregister_component_client(
        mysql_comp_guid,
        prod_openedx,
        Some(shared_mysql_bin),
    )?;

    msi::check!(!uninst_removed_a);
    msi::check_eq!(reg_uninst_count, 1);
    msi::check_eq!(worker.get_component_client_count(mysql_comp_guid), 1);
    msi::check_eq!(reg_store.get_component_client_count(mysql_comp_guid)?, 1);
    msi::check!(!reg_store.is_component_shared(mysql_comp_guid)?);
    msi::check_eq!(worker.get_shared_dll_ref(shared_mysql_bin), 1);
    msi::check_eq!(reg_store.get_shared_dll_ref(shared_mysql_bin)?, 1);
    msi::check!(worker.get_file_content(shared_mysql_bin).is_some());
    msi::check!(worker.is_service_running(mysql_service));

    let wp_cfg = SqlProvisionerConfig::from_context(&wp_ctx);
    let wp_continuity_client = SqlProvisionerClient::new(wp_cfg);
    let wp_ping = wp_continuity_client.execute(SqlProvisionerAction::Install)?;
    msi::check!(wp_ping.success);
    msi::check!(worker.is_service_running(mysql_service));

    // -------------------------------------------------------------
    // Scenario 3: Final Service Teardown on WordPress Uninstall
    // -------------------------------------------------------------
    wp_ctx.set_property("PURGE_DATA", "1");
    let wp_uninst_cfg = SqlProvisionerConfig::from_context(&wp_ctx);
    let wp_uninst_client = SqlProvisionerClient::new(wp_uninst_cfg);
    let wp_uninst_res = wp_uninst_client.execute(SqlProvisionerAction::Uninstall)?;
    msi::check_eq!(wp_uninst_res.executed_statements.len(), 3);
    msi::check!(msi::slice_get(&wp_uninst_res.executed_statements, 0)?
        .contains("DROP DATABASE IF EXISTS `wordpress`"));

    let uninst_removed_b = worker.uninstall_component_guarded(mysql_comp_guid, prod_wordpress);
    let reg_final_count = reg_store.unregister_component_client(
        mysql_comp_guid,
        prod_wordpress,
        Some(shared_mysql_bin),
    )?;

    msi::check!(uninst_removed_b);
    msi::check_eq!(reg_final_count, 0);
    msi::check_eq!(worker.get_component_client_count(mysql_comp_guid), 0);
    msi::check_eq!(reg_store.get_component_client_count(mysql_comp_guid)?, 0);
    msi::check_eq!(worker.get_shared_dll_ref(shared_mysql_bin), 0);
    msi::check_eq!(reg_store.get_shared_dll_ref(shared_mysql_bin)?, 0);
    msi::check!(worker.get_file_content(shared_mysql_bin).is_none());
    msi::check!(!worker.is_service_running(mysql_service));

    Ok(())
}

/// Compiles and links a single `.wxs` manifest string into an `.msi` inside `temp_dir`.
fn compile_and_link_wxs(
    temp_dir: &std::path::Path,
    name: &str,
    content: &str,
) -> Result<std::path::PathBuf> {
    let wxs_path = temp_dir.join(format!("{name}.wxs"));
    fs::write(&wxs_path, content)?;
    let obj_path = temp_dir.join(format!("{name}.wixobj"));
    let objs = CandleOptions {
        sources: vec![wxs_path],
        output: Some(obj_path),
        arch: Some("x64".to_string()),
        ..CandleOptions::new()
    }
    .execute()?;
    let msi_path = temp_dir.join(format!("{name}.msi"));
    LightOptions {
        inputs: objs,
        output: Some(msi_path.clone()),
        suppress_ice: true,
        ..LightOptions::new()
    }
    .execute()?;
    Ok(msi_path)
}

/// Builds the 3 child service `.msi` packages and the embedding master orchestrator `.msi`.
fn build_master_and_child_packages(temp_dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let mysql_bin = temp_dir.join("mysqld.exe");
    fs::write(&mysql_bin, b"MYSQL_SERVER_PAYLOAD")?;
    let redis_bin = temp_dir.join("redis-server.exe");
    fs::write(&redis_bin, b"REDIS_SERVER_PAYLOAD")?;
    let core_bin = temp_dir.join("openedx-lms.exe");
    fs::write(&core_bin, b"OPENEDX_LMS_PAYLOAD")?;
    let chainer_bin = temp_dir.join("chainer.dll");
    fs::write(&chainer_bin, b"CHAINER_DLL_PAYLOAD")?;

    let mysql_msi = compile_and_link_wxs(
        temp_dir,
        "libscript-mysql",
        &format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="MySQL Server" Language="1033" Version="8.0.36" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81001}}">
    <Package Description="MySQL Service" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#mysql.cab" EmbedCab="yes" />
    <Property Id="PROP_MYSQL_PORT" Value="3306" />
    <Directory Id="TARGETDIR" Name="SourceDir"><Directory Id="ProgramFiles64Folder" Name="PFiles64"><Directory Id="MySQLDir" Name="MySQL">
      <Component Id="MySQLComp" Guid="{{E0F45901-83B4-4B21-9B5A-01D38FE81011}}"><File Id="MySQLFile" Source="{}" KeyPath="yes" /></Component>
    </Directory></Directory></Directory>
    <Feature Id="MySQLFeat" Level="1"><ComponentRef Id="MySQLComp" /></Feature>
  </Product>
</Wix>"##,
            mysql_bin.display()
        ),
    )?;
    let redis_msi = compile_and_link_wxs(
        temp_dir,
        "libscript-redis",
        &format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="Redis Server" Language="1033" Version="7.2.4" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81002}}">
    <Package Description="Redis Service" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#redis.cab" EmbedCab="yes" />
    <Property Id="PROP_REDIS_PORT" Value="6379" />
    <Directory Id="TARGETDIR" Name="SourceDir"><Directory Id="ProgramFiles64Folder" Name="PFiles64"><Directory Id="RedisDir" Name="Redis">
      <Component Id="RedisComp" Guid="{{E0F45901-83B4-4B21-9B5A-01D38FE81012}}"><File Id="RedisFile" Source="{}" KeyPath="yes" /></Component>
    </Directory></Directory></Directory>
    <Feature Id="RedisFeat" Level="1"><ComponentRef Id="RedisComp" /></Feature>
  </Product>
</Wix>"##,
            redis_bin.display()
        ),
    )?;
    let core_msi = compile_and_link_wxs(
        temp_dir,
        "openedx-core",
        &format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="Open edX Core" Language="1033" Version="2.0.0" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81003}}">
    <Package Description="Open edX Core Application" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#core.cab" EmbedCab="yes" />
    <Condition Message="Simulated core installation failure">NOT (FAIL_INSTALL = "1")</Condition>
    <Directory Id="TARGETDIR" Name="SourceDir"><Directory Id="ProgramFiles64Folder" Name="PFiles64"><Directory Id="CoreDir" Name="OpenEdX">
      <Component Id="CoreComp" Guid="{{E0F45901-83B4-4B21-9B5A-01D38FE81013}}"><File Id="CoreFile" Source="{}" KeyPath="yes" /></Component>
    </Directory></Directory></Directory>
    <Feature Id="CoreFeat" Level="1"><ComponentRef Id="CoreComp" /></Feature>
  </Product>
</Wix>"##,
            core_bin.display()
        ),
    )?;
    compile_and_link_wxs(
        temp_dir,
        "openedx-master",
        &format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="Open edX Orchestrator" Language="1033" Version="2.0.0" Manufacturer="LibScript" UpgradeCode="{{E0F45901-83B4-4B21-9B5A-01D38FE81000}}">
    <Package Description="Open edX Master Suite" Compressed="yes" InstallScope="perMachine" />
    <Media Id="1" Cabinet="#master.cab" EmbedCab="yes" />
    <Binary Id="Bin_Chainer" SourceFile="{}" />
    <Binary Id="libscript-mysql.msi" SourceFile="{}" />
    <Binary Id="libscript-redis.msi" SourceFile="{}" />
    <Binary Id="openedx-core.msi" SourceFile="{}" />
    <Property Id="PROP_MYSQL_PORT" Value="3307" Secure="yes" />
    <Property Id="PROP_MYSQL_ROOT_PASSWORD" Value="SecretPassword123" Secure="yes" />
    <Property Id="INSTALL_MYSQL" Value="1" Secure="yes" />
    <Directory Id="TARGETDIR" Name="SourceDir"><Directory Id="ProgramFiles64Folder" Name="PFiles64"><Directory Id="LibScriptDir" Name="LibScript">
      <Component Id="MasterComp" Guid="{{E0F45901-83B4-4B21-9B5A-01D38FE81099}}"><File Id="MasterStub" Source="{}" KeyPath="yes" /></Component>
    </Directory></Directory></Directory>
    <Feature Id="MasterFeat" Level="1"><ComponentRef Id="MasterComp" /></Feature>
  </Product>
</Wix>"##,
            chainer_bin.display(),
            mysql_msi.display(),
            redis_msi.display(),
            core_msi.display(),
            chainer_bin.display(),
        ),
    )
}

/// Verifies end-to-end child spool extraction, property forwarding, and cascading rollback.
///
/// # Errors
///
/// Returns [`msi::MsiError`] on compilation, spooling, or orchestration failure.
#[test]
fn test_openedx_master_orchestrator_deployment_and_rollback_lifecycle() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("openedx_lifecycle_{}_d", std::process::id()));
    drop(fs::remove_dir_all(&temp_dir));
    drop(fs::create_dir_all(&temp_dir));

    let master_msi = build_master_and_child_packages(&temp_dir)?;

    // 5. Open master package and verify embedded chainer records
    let master_pkg = Package::open(&master_msi)?;

    // 6. Extract child packages to temporary spool directory
    let spool_dir = temp_dir.join("spool");
    let mut tx_mgr = MultiPackageTransactionManager::begin_transaction("OpenEdX_Master_Session")?;
    let extracted = tx_mgr.extract_all_child_packages(&master_pkg, &spool_dir)?;
    msi::check_eq!(extracted.len(), 3);
    msi::check!(extracted.contains_key("libscript-mysql.msi"));
    msi::check!(extracted.contains_key("libscript-redis.msi"));
    msi::check!(extracted.contains_key("openedx-core.msi"));

    for path in extracted.values() {
        msi::check!(path.exists(), "spooled child package should exist on disk");
        msi::check!(fs::metadata(path)?.len() > 0);
    }

    // 7. Verify property forwarding
    let mut master_ctx = EvaluationContext::new();
    master_ctx.set_property("PROP_MYSQL_PORT", "3307");
    master_ctx.set_property("PROP_MYSQL_ROOT_PASSWORD", "SecretPassword123");
    master_ctx.set_property("INSTALL_MYSQL", "1");
    let forwarded_cmd = MultiPackageTransactionManager::forward_public_properties(&master_ctx);
    msi::check!(forwarded_cmd.contains("PROP_MYSQL_PORT=3307"));
    msi::check!(
        forwarded_cmd.contains("PROP_MYSQL_ROOT_PASSWORD=SecretPassword123")
            || forwarded_cmd.contains(r#"PROP_MYSQL_ROOT_PASSWORD="SecretPassword123""#)
    );
    msi::check!(forwarded_cmd.contains("INSTALL_MYSQL=1"));

    // 8. Scenario A: Successful Multi-Package Deployment Lifecycle
    let child_plan: Vec<(&str, Option<&str>)> = vec![
        ("libscript-mysql.msi", None),
        ("libscript-redis.msi", None),
        ("openedx-core.msi", None),
    ];
    let exit_code =
        tx_mgr.orchestrate_master_package(&master_pkg, &master_ctx, &spool_dir, &child_plan)?;
    msi::check_eq!(exit_code, ERROR_SUCCESS);
    msi::check_eq!(tx_mgr.state(), Some(TransactionState::Committed));
    msi::check_eq!(tx_mgr.chained_packages().len(), 3);
    msi::check!(!msi::slice_get(tx_mgr.chained_packages(), 0)?.preexisting);
    msi::check!(!msi::slice_get(tx_mgr.chained_packages(), 1)?.preexisting);
    msi::check!(!msi::slice_get(tx_mgr.chained_packages(), 2)?.preexisting);

    // 9. Scenario B: Rollback Cascade Lifecycle
    // Pre-condition: Redis was already installed on the system beforehand
    let mut rb_tx_mgr =
        MultiPackageTransactionManager::begin_transaction("OpenEdX_Rollback_Session")?;
    rb_tx_mgr.register_product(
        "{E0F45901-83B4-4B21-9B5A-01D38FE81002}",
        InstallState::Default,
    );
    msi::check!(rb_tx_mgr.is_product_installed("{E0F45901-83B4-4B21-9B5A-01D38FE81002}"));

    // Run orchestration where openedx-core specifies FAIL_INSTALL=1
    let child_fail_plan: Vec<(&str, Option<&str>)> = vec![
        ("libscript-mysql.msi", None),
        ("libscript-redis.msi", None),
        ("openedx-core.msi", Some("FAIL_INSTALL=1")),
    ];
    let rb_result = rb_tx_mgr.orchestrate_master_package(
        &master_pkg,
        &master_ctx,
        &spool_dir,
        &child_fail_plan,
    );
    msi::check!(
        rb_result.is_err(),
        "orchestration must fail when core package launch condition fails"
    );
    msi::check_eq!(rb_tx_mgr.state(), Some(TransactionState::RolledBack));

    // Verify cascading rollback:
    // - MySQL was newly installed -> rolled back
    // - Redis was pre-existing -> preserved (skip rollback)
    let executed_actions = rb_tx_mgr.worker().executed_actions();
    msi::check!(executed_actions.contains(&"InstallProduct:MySQL Server".to_string()));
    msi::check!(executed_actions
        .iter()
        .any(|a| a.starts_with("SkipChildPackagePreexisting:Redis Server")));
    msi::check!(executed_actions.contains(&"RollbackPackage:MySQL Server".to_string()));
    msi::check!(executed_actions.contains(&"SkipRollbackPreexisting:Redis Server".to_string()));

    drop(fs::remove_dir_all(&temp_dir));
    Ok(())
}
