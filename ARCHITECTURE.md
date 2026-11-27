# System Architecture of `msi-rs`

`msi-rs` is an industrial-grade, memory-safe, pure-Rust implementation of the Microsoft Windows Installer technology stack. It provides complete cross-platform tooling, readers, writers, compilers, execution runtimes, and graphical/terminal user interfaces across Linux, macOS, FreeBSD, illumos/Solaris, and Windows.

This document provides a comprehensive technical reference for the architecture, physical container representations, relational database schemas, compilation pipelines, transactional execution lifecycles, cross-platform operating system abstractions, and foreign language bindings comprising `msi-rs`.

---

## Table of Contents

1. [High-Level Architectural Overview](#1-high-level-architectural-overview)
2. [Workspace Organization & Crate Topology](#2-workspace-organization--crate-topology)
3. [Container & Storage Layer Subsystems](#3-container--storage-layer-subsystems)
   - [Compound File Binary Format ([MS-CFB]) Engine](#compound-file-binary-format-ms-cfb-engine)
   - [Microsoft Cabinet (CAB) Archive Engine](#microsoft-cabinet-cab-archive-engine)
4. [Relational Database Subsystem & SQL Engine](#4-relational-database-subsystem--sql-engine)
   - [System Catalogs & Physical Layout](#system-catalogs--physical-layout)
   - [Dual-Stream String Pool](#dual-stream-string-pool)
   - [Standard Schema Taxonomy](#standard-schema-taxonomy)
   - [Embedded SQL Dialect & AST Executor](#embedded-sql-dialect--ast-executor)
   - [IDT Table Serialization & Transforms (`.mst`)](#idt-table-serialization--transforms-mst)
5. [WiX Toolset Pipeline (`candle`, `light`, `dark`, `wix`)](#5-wix-toolset-pipeline-candle-light-dark-wix)
   - [Preprocessor Engine](#preprocessor-engine)
   - [XML Parser & Compiler (`candle` Parity)](#xml-parser--compiler-candle-parity)
   - [Intermediate Object Model (`.wixobj`)](#intermediate-object-model-wixobj)
   - [Linker, Symbol Graph Solver & Binder (`light` Parity)](#linker-symbol-graph-solver--binder-light-parity)
   - [Built-In Internal Consistency Evaluators (ICE)](#built-in-internal-consistency-evaluators-ice)
   - [Decompilation, Harvesting, Patching & Libraries](#decompilation-harvesting-patching--libraries)
6. [Execution Engine & Two-Phase Transaction Lifecycle](#6-execution-engine--two-phase-transaction-lifecycle)
   - [Command-Line Interface Parity (`msiexec.exe`)](#command-line-interface-parity-msiexecexe)
   - [Property Scoping & Condition Evaluation](#property-scoping--condition-evaluation)
   - [Volume Costing Engine](#volume-costing-engine)
   - [Two-Phase Execution Model & Typestate Safety](#two-phase-execution-model--typestate-safety)
   - [Privileged Worker Boundary, Escalation & IPC](#privileged-worker-boundary-escalation--ipc)
   - [Physical Rollback Quarantine (`.rbf`) & Unwinding](#physical-rollback-quarantine-rbf--unwinding)
   - [Custom Action Dispatcher & Script Runtimes](#custom-action-dispatcher--script-runtimes)
7. [Cross-Platform OS Translation Layer (`msi-platform`)](#7-cross-platform-os-translation-layer-msi-platform)
   - [Standard Directory Path Translation](#standard-directory-path-translation)
   - [POSIX Permissions, SDDL Translation & ACLs](#posix-permissions-sddl-translation--acls)
   - [Service Supervision (systemd, launchd, rc.d, SMF)](#service-supervision-systemd-launchd-rcd-smf)
   - [Desktop Integration & Launcher Synthesis](#desktop-integration--launcher-synthesis)
   - [Transactional Registry Emulation & Offline REGF Hives](#transactional-registry-emulation--offline-regf-hives)
8. [User Interface & Presentation Subsystems](#8-user-interface--presentation-subsystems)
   - [Headless UI Engine & State Machine](#headless-ui-engine--state-machine)
   - [Dialog Math, Font Rasterization & Layout](#dialog-math-font-rasterization--layout)
   - [Desktop Native GUI Runtime (`msi-gui`)](#desktop-native-gui-runtime-msi-gui)
   - [Terminal Text Wizard (`TerminalWizard` / `msi-cli --tui`)](#terminal-text-wizard-terminalwizard--msi-cli---tui)
9. [Language Bindings & Foreign Function Interfaces](#9-language-bindings--foreign-function-interfaces)
   - [C-ABI Shared Library (`msi-ffi`)](#c-abi-shared-library-msi-ffi)
   - [Native Python Extension (`msi-python`)](#native-python-extension-msi-python)
10. [Design Patterns, Safety Guarantees & Quality Mandates](#10-design-patterns-safety-guarantees--quality-mandates)

---

## 1. High-Level Architectural Overview

The Windows Installer architecture is traditionally a tightly coupled Win32 system service (`msiserver`), OLE Compound File storage layer, relational database engine, cabinet decompressor, and Win32 UI framework.

`msi-rs` decomposes this system into a clean, layered, memory-safe architecture written from first principles in Rust. The stack eliminates all runtime dependencies on Windows operating systems, the Microsoft .NET Framework, or compatibility runtimes like Wine.

```mermaid
graph TB
    subgraph UI_CLI["Presentation & Command Layer"]
        CLI["msi-cli / msiexec<br/>(Drop-In CLI Drop)"]
        WIX_TOOLS["WiX Tools Binaries<br/>(candle, light, dark, heat, lit, pyro, torch, smoke, wix)"]
        GUI["msi-gui<br/>(X11 PutImage / SoftwareBuffer)"]
        TUI["TerminalWizard<br/>(msi-cli --tui / Raw Mode)"]
    end

    subgraph BINDINGS["Language Interoperability"]
        FFI["msi-ffi<br/>(C-ABI / include/msi.h)"]
        PY["msi-python<br/>(PyO3 Native Extension / _msi)"]
    end

    subgraph CORE_ENGINE["Core Library Engine (crates/msi)"]
        WIX_PIPE["WiX Toolset Pipeline<br/>(Preprocessor, Compiler, Linker, ICE, Harvester)"]
        EXEC["Execution Engine<br/>(Two-Phase Transaction, Costing, Conditions, Scripts)"]
        DB["Database Engine<br/>(83+ Relational Schemas, Catalogs, SQL Parser/Executor, IDT)"]
        UI_ENGINE["UI State Machine<br/>(Headless Engine, Dialog Units, Event Dispatcher)"]
        PLATFORM["Platform Translation Layer<br/>(POSIX Paths, systemd/launchd, Registry Emulation, Desktop)"]
    end

    subgraph STORAGE["Physical Container & Compression Layer"]
        CFB["Compound File Binary Format ([MS-CFB])<br/>(v3/v4 Sectors, FAT, MiniFAT, Red-Black Directory Tree)"]
        CAB["Microsoft Cabinet (CAB) & WIM/ESD Engine<br/>(MSZIP, LZX 32KB-2MB, Quantum, XPRESS, LZMS)"]
    end

    subgraph HOST_OS["Host Operating Systems"]
        LINUX["Linux (FHS / systemd / XDG)"]
        MACOS["macOS (launchd / .app / defaults)"]
        BSD["FreeBSD / illumos (rc.d / SMF)"]
        WIN["Windows (NTFS / Win32 API)"]
    end

    CLI --> EXEC
    WIX_TOOLS --> WIX_PIPE
    GUI --> UI_ENGINE
    TUI --> UI_ENGINE
    FFI --> CORE_ENGINE
    PY --> CORE_ENGINE

    WIX_PIPE --> DB
    WIX_PIPE --> CAB
    EXEC --> DB
    EXEC --> PLATFORM
    UI_ENGINE --> EXEC

    DB --> CFB
    EXEC --> CAB
    PLATFORM --> HOST_OS
```

---

## 2. Workspace Organization & Crate Topology

The `msi-rs` project is configured as a high-cohesion Cargo workspace consisting of five specialized crates:

```mermaid
graph TD
    subgraph Cargo_Workspace["msi-rs Workspace (Cargo.toml)"]
        MSI["crates/msi<br/>(Core Library Engine)"]
        MSI_CLI["crates/msi-cli<br/>(Command-Line Binaries)"]
        MSI_GUI["crates/msi-gui<br/>(Desktop Graphical Installer)"]
        MSI_FFI["crates/msi-ffi<br/>(C-ABI Shared/Static Lib)"]
        MSI_PY["crates/msi-python<br/>(Native Python PyO3 Module)"]
    end

    MSI_CLI -->|depends on| MSI
    MSI_GUI -->|depends on| MSI
    MSI_FFI -->|depends on| MSI
    MSI_PY -->|depends on| MSI
```

### Crate Responsibilities

| Crate Path | Target Output | Primary Responsibilities |
| :--- | :--- | :--- |
| `crates/msi` | `libmsi.rlib` | Core implementation: [MS-CFB] container, CAB & WIM/ESD compression algorithms, relational database tables, SQL parser/executor, WiX compilation/linking pipeline, two-phase transaction execution engine, POSIX translation, bare-metal provisioning, and headless UI engine. |
| `crates/msi-cli` | 19 Native Binaries | Drop-in replacement for `msiexec.exe` and full suite of standalone WiX, msitools, and Windows SDK executables: `msi-cli`, `msiexec`, `candle`, `light`, `dark`, `heat`, `lit`, `pyro`, `smoke`, `torch`, `wix`, `wixl`, `msiinfo`, `msibuild`, `msidb`, `msidump`, `msidiff`, `msiextract`, `msinfo32`. |
| `crates/msi-gui` | Native Binary `msi-gui` | Interactive cross-platform desktop wizard application powered by `ImmediateLayoutMapper`, `SoftwareBuffer`, and pure-Rust X11R6 `PutImage` window presentation, with deterministic `--headless` / `--screenshot` modes and semantic `AccessibilityTree` node publishing. |
| `crates/msi-ffi` | `libmsi_ffi.so` / `.dylib` / `.dll` / `.a` | C-compatible Foreign Function Interface (`include/msi.h`), binary-compatible Win32 `msi.dll` drop-in replacement (`stdcall`/`system`), and COM/OLE Automation server (`IUnknown`, `IDispatch`, `IStorage`, `Installer`) with strict panic isolation boundaries (`catch_unwind`). |
| `crates/msi-python` | `_msi` (C-Extension) | Native Python 3 extension built with PyO3. Exposes object-oriented package creation, version parsing, inspection, and WiX compilation directly to Python codebases. |

---

## 3. Container & Storage Layer Subsystems

Windows Installer files (`.msi`, `.msm`, `.msp`, `.mst`) are structured storage files complying with Microsoft specifications. At the physical layer, `msi-rs` implements pure-Rust readers, writers, and stream allocators.

### Compound File Binary Format ([MS-CFB]) Engine

The Compound File Binary Format (specified in **[MS-CFB]**) acts as an in-file virtual filesystem consisting of structured sectors, allocation tables, and directory entries arranged in a Red-Black balanced tree.

```mermaid
graph TB
    subgraph CFB_CONTAINER["Compound File Binary Format Container ([MS-CFB])"]
        HDR["Header (512B / 4096B)<br/>Signature: 0xD0CF11E0A1B11AE1<br/>Sector Size: 2^SectorShift"]
        DIFAT["Double-Indirect FAT (DIFAT)<br/>Chains FAT Sector Allocation"]
        FAT["File Allocation Table (FAT)<br/>Sectors >= MiniStreamCutoff (4096B)"]
        MINIFAT["MiniFAT<br/>Sectors < MiniStreamCutoff (64B Slices)"]
        DIR_TREE["Directory Entries (128B)<br/>Red-Black Balanced Search Tree"]
        MINI_STREAM["Mini-Stream Container<br/>Allocated within root storage"]
    end

    HDR --> DIFAT
    DIFAT --> FAT
    FAT --> MINIFAT
    FAT --> DIR_TREE
    FAT --> MINI_STREAM

    DIR_TREE -->|Left Child| DIR_NODE1["DirEntry: Stream"]
    DIR_TREE -->|Right Child| DIR_NODE2["DirEntry: Storage"]
    DIR_TREE -->|Root Storage| MINI_STREAM
```

#### Key Technical Invariants in `cfb`
1. **Header Validation**:
   - Signature: Exact byte sequence `0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1`.
   - Byte Order Marker: `0xFFFE` (Little-Endian).
   - Major Versions: Supports Version 3 (512-byte sector, 64-byte mini sector) and Version 4 (4096-byte sector).
   - Header CLSID: Verified to be all zeroes per MS-CFB specification.
2. **Root Storage CLSID (`0x50`..`0x60` in Directory Entry 0)**:
   - While CFB Header CLSID must be zeroed, the Root Entry (`DirectoryEntry 0`) contains the OLE storage class identifier that Windows Installer strictly validates prior to UI initialization:
     - MSI Package: `{000c1084-0000-0000-c000-000000000046}` (`[0x84, 0x10, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46]`).
     - MSI Transform: `{000c1082-0000-0000-c000-000000000046}`.
     - MSI Patch: `{000c1086-0000-0000-c000-000000000046}`.
   - Failure to stamp the MSI Package CLSID causes native Windows `msiexec.exe` to abort with error 1620 (`ERROR_INSTALL_PACKAGE_INVALID`).
3. **Directory Tree Red-Black Balancing**:
   - Each directory entry occupies exactly 128 bytes.
   - Child entries (`dirid`) are arranged in an ordered binary tree sorted using standard CFB string comparison: comparing UTF-16 character codes case-insensitively for ASCII uppercase/lowercase conversions.
   - Node color flags (`ColorFlag::Red = 0`, `ColorFlag::Black = 1`) maintain tree balance.
4. **MSI Stream Name Compression / Mangling**:
   - Table streams in MSI databases are encoded to fit within the 31-character limit of CFB directory names.
   - Prefix character `!` (ASCII `0x21`) or `0x4840` is prepended for table streams.
   - Compression combines pairs of 6-bit characters into 12-bit code points selected from a 64-character alphabet subset (`0-9`, `A-Z`, `a-z`, `_`, `.`).
   - Special streams (`\005SummaryInformation`, `\005DigitalSignature`) retain standard OLE Property Set prefixes.
5. **SummaryInformation Stream Architecture & Template Property**:
   - The `\005SummaryInformation` stream is an OLE Property Set with format identifier `FMTID_SummaryInformation` (`{F29F85E0-4FF9-1068-AB91-08002B27B3D9}`).
   - Property `PID_TEMPLATE` (0x0007) defines `[Platform];[Language]` (e.g. `x64;1033`, `Intel;1033`, `Arm64;1033`).
   - Windows Installer enforces architecture compatibility against the host OS before invoking `InstallUISequence`. Omission of this property or specifying 32-bit `Intel` when installing 64-bit components results in error 1620.

---

### Microsoft Cabinet (CAB) Archive Engine

Cabinet archives store the compressed payloads of MSI packages, either embedded as internal CFB streams (e.g. `#cab1.cab`) or as external `.cab` files.

```mermaid
graph LR
    subgraph CAB_FILE["Cabinet Archive (.cab) Layout"]
        CFHEADER["CFHEADER<br/>Signature: 'MSCF'<br/>Folder Count, File Count"]
        CFFOLDER["CFFOLDER<br/>Compression Method<br/>Data Block Count"]
        CFFILE["CFFILE Entries<br/>Uncompressed Size, Offset<br/>Attributes, UTF/ANSI Name"]
        CFDATA["CFDATA Blocks<br/>Checksum (32-bit CRC-like)<br/>Compressed Bytes (<= 32KB)<br/>Uncompressed Bytes (<= 64KB)"]
    end

    CFHEADER --> CFFOLDER
    CFFOLDER --> CFFILE
    CFFOLDER --> CFDATA

    subgraph DECOMP["Decompression Pipeline"]
        CHK["csum_compute Polynomial"]
        DEC{"Decompression Type"}
        MSZIP_DEC["MSZIP Engine<br/>RFC 1951 Deflate<br/>32KB Window Reset"]
        LZX_DEC["LZX Engine<br/>32KB - 2MB Sliding Window<br/>Intel 80x86 0xE8 Translation<br/>3 Huffman Modes"]
        QUANT_DEC["Quantum Engine<br/>Adaptive Arithmetic Coding<br/>Probability Frequency Tables"]
    end

    CFDATA --> CHK
    CHK --> DEC
    DEC -->|Type 0x0001| MSZIP_DEC
    DEC -->|Type 0x0003| LZX_DEC
    DEC -->|Type 0x0002| QUANT_DEC
```

#### Compression Engine Specifications
- **Polynomial Checksum (`csum_compute`)**:
  - Validates `CFDATA` block integrity using Microsoft's specialized cumulative 32-bit checksum algorithm (`CSUMCompute`).
- **MSZIP Decompressor**:
  - Implements RFC 1951 DEFLATE decompression preceded by a two-byte magic header `0x43, 0x4B` (`CK`).
  - Resets the 32KB sliding history dictionary at each `CFDATA` block boundary.
- **LZX Engine**:
  - Sliding history window ranges from 32KB ($2^{15}$ bits) to 2MB ($2^{21}$ bits).
  - Intel 80x86 call instruction translation (`0xE8` translation preprocessing and postprocessing) detects `CALL` offsets and translates absolute addresses to relative offsets for improved compression entropy.
  - Three distinct block Huffman tree codings: Verbatim (Type 1), Aligned Offset (Type 2), and Uncompressed (Type 3).
- **Quantum Engine**:
  - Adaptive arithmetic range coder maintaining dynamically adjusted cumulative symbol frequency distribution models across blocks.
- **Multi-Cabinet Split Sets**:
  - Full support for multi-volume media splitting across multiple disks (`szCabinetPrev`, `szCabinetNext`).
  - Handles folder continuation boundaries (`IFOLDER_PREV`, `IFOLDER_NEXT`, `IFOLDER_SPANS`).
  - Media prompt callback abstractions supporting physical CD-ROM (650MB/700MB) and DVD (4.7GB) layout budgets.

---

## 4. Relational Database Subsystem & SQL Engine

The Windows Installer database is a fully relational database implemented on top of CFB stream storage.

```mermaid
graph TD
    subgraph MSI_DB["MSI Relational Database Engine"]
        CATALOG["System Catalogs<br/>_Tables, _Columns, _Streams, _Storages"]
        STRING_POOL["Dual-Stream String Pool<br/>_StringPool (Lengths, Refs, Codepage)<br/>_StringData (Contiguous Buffer)"]
        SUMM_INFO["Summary Information<br/>\005SummaryInformation (OLE Property Set)"]
        TABLE_STORAGE["Table Streams (!TableName)<br/>Fixed-Length Record Arrays"]
    end

    CATALOG --> TABLE_STORAGE
    STRING_POOL --> TABLE_STORAGE

    subgraph SQL_SUB["Embedded SQL Engine"]
        LEXER["Lexer<br/>Keywords, Identifiers, Literals"]
        PARSER["Parser<br/>Recursive Descent / Operator Precedence"]
        AST["AST Representation<br/>Select, Insert, Update, Delete, Create, Alter, Drop"]
        EXEC["Executor<br/>Evaluates against Database"]
    end

    SQL_SUB --> MSI_DB
```

### System Catalogs & Physical Layout
- **`_Tables`**: Contains the names of all persistent tables in the database.
- **`_Columns`**: Stores metadata for every column across all tables: Table Name, Column Number, Column Name, and Column Bitmask Type.
- **`_Streams`**: Index of embedded binary data streams stored directly in the CFB container.
- **`_Storages`**: Index of nested sub-storages (used for transform files and nested installations).

### Dual-Stream String Pool
All strings in the database are deduplicated and managed via two coordinated streams:
1. **`_StringPool`**: A sequence of 4-byte entries. The first entry is the codepage header (`0x0000`, followed by the codepage, such as Windows-1252 or UTF-8 `65001`). Subsequent entries store the byte length and reference count for each string ID.
2. **`_StringData`**: A raw byte stream containing concatenated string characters without null terminators.

### Standard Schema Taxonomy
`msi-rs` defines all **83+ standard and extended database table schemas**, strongly typed with compile-time descriptors:

```mermaid
graph LR
    subgraph SCHEMAS["83+ Database Schemas"]
        CORE["Core Packaging (18 Tables)<br/>Component, Feature, File, Directory,<br/>Media, Property, Binary, Module*..."]
        SEQ["Sequences (6 Tables)<br/>InstallExecuteSequence, InstallUISequence,<br/>AdminExecuteSequence, CustomAction..."]
        CONFIG["Configuration (19 Tables)<br/>Registry, Environment, Shortcut,<br/>ServiceInstall, ServiceControl, AppSearch..."]
        FILE_MGMT["File Mgmt (6 Tables)<br/>CreateFolder, MoveFile, DuplicateFile,<br/>RemoveFile, IniFile..."]
        COM["COM, Shell & SxS (10 Tables)<br/>Class, ProgId, TypeLib, Extension,<br/>Verb, MIME, MsiAssembly..."]
        UI["UI & Presentation (16 Tables)<br/>Dialog, Control, ControlEvent,<br/>ControlCondition, EventMapping..."]
        POSIX["POSIX, Chainer & SQL (10 Tables)<br/>PosixFile, PosixSymlink, PosixDaemon,<br/>MsiEmbeddedChainer, SqlDatabase, _Validation..."]
    end
```

### Embedded SQL Dialect & AST Executor
`msi-rs` includes a dedicated SQL parser and execution engine that adheres to the Win32 MSI SQL syntax:
- **Supported Statements**: `SELECT [DISTINCT]`, `INSERT INTO`, `UPDATE`, `DELETE FROM`, `CREATE TABLE`, `ALTER TABLE`, `DROP TABLE`, `HOLD`, `FREE`.
- **Filtering & Expressions**: Complex `WHERE` clauses supporting `AND`, `OR`, `NOT`, `IS NULL`, `IS NOT NULL`, `=`, `<>`, `<`, `>`, `<=`, `>=`, and `LIKE` pattern matching.
- **Execution Target**: Operates directly over the in-memory `Database` structure, validating foreign keys, column data types, and primary key constraints.

### IDT Table Serialization & Transforms (`.mst`)
- **IDT Architecture**: Reads and writes standard tab-delimited text representations (`.idt`) matching the Windows Installer SDK specification. Lines 1–3 define column names, type definitions (`s<len>`, `i2`, `i4`, `v0`, etc.), and table/primary key declarations, followed by tab-delimited row records.
- **Database Transforms (`.mst`)**:
  - Generates relational diffs between two `Database` instances.
  - Produces structured `TableTransform` operations: added tables, dropped tables, and row-level operations (`Insert`, `Delete`, `Modify`).
  - Supports SDK transform validation masks (`MSITRANSFORM_VALIDATE_PRODUCT`, `UPGRADECODE`, `MAJORVERSION`, etc.).
  - Serializes into CFB transform files or applies `.mst` packages onto existing databases in real time.

---

## 5. WiX Toolset Pipeline (`candle`, `light`, `dark`, `wix`)

`msi-rs` implements a drop-in replacement for the WiX toolchain, compiling declarative WiX XML source documents into final MSI installation packages without requiring the .NET Framework or Windows SDKs.

```mermaid
flowchart TD
    WXS["WiX Source File (.wxs, .wxi)"]
    
    subgraph CANDLE_PIPELINE["Candle Compilation Pipeline"]
        PRE["Preprocessor<br/>$(var.X), $(env.X), $(sys.X)<br/>&lt;?if?&gt;, &lt;?foreach?&gt;, &lt;?include?&gt;"]
        XML_P["XML Parser<br/>Line & Column Tracking<br/>Schema Validation (v3, v4, v5, POSIX)"]
        COMP["Compiler<br/>Translates Elements to Sections<br/>Emits Symbols & Unresolved References"]
    end

    WXS --> PRE
    PRE --> XML_P
    XML_P --> COMP
    
    WIXOBJ["Intermediate Object (.wixobj)<br/>Binary Serialized AST"]
    COMP --> WIXOBJ

    subgraph LIGHT_PIPELINE["Light Linker & Binder Pipeline"]
        SOLV["Symbol Graph Solver<br/>Resolves Component, Directory, Feature Refs<br/>Detects Missing / Duplicate Symbols"]
        SEQ_INJ["Standard Action Sequencer<br/>Injects Standard Sequences<br/>(CostInitialize -> InstallFinalize)"]
        DIR_RES["Directory Hierarchy Resolver<br/>Expands TARGETDIR, ProgramFilesFolder..."]
        ICE_VAL["ICE Validation Engine<br/>ICE01, ICE02, ICE03, ICE18, ICE33, ICE80..."]
        MEDIA_BIND["Media & Cabinet Binder<br/>Calculates File Sequences<br/>Packs MSZIP / LZX Cabinets"]
        CFB_GEN["CFB Packaging Engine<br/>Constructs OLE Streams & Catalogs"]
    end

    WIXOBJ --> SOLV
    SOLV --> SEQ_INJ
    SEQ_INJ --> DIR_RES
    DIR_RES --> ICE_VAL
    ICE_VAL --> MEDIA_BIND
    MEDIA_BIND --> CFB_GEN

    OUTPUT["Output Windows Installer Package (.msi / .msm)"]
    CFB_GEN --> OUTPUT
```

### Preprocessor Engine
- **Variable Expansions**: Dynamically resolves variables from three scopes:
  - `$(var.NAME)`: User-defined preprocessor variables.
  - `$(env.VAR)`: Host environment variables.
  - `$(sys.CURRENTDIR)`: Intrinsic system and compiler properties.
- **Conditional Directives**: Evaluates nested `<?if?>`, `<?elseif?>`, `<?else?>`, and `<?endif?>` directives supporting literal string comparisons, numerical evaluations, and variable existence checks (`$(var.BuildType) = "Release"`).
- **Looping & File Inclusions**: Recursively processes `<?include path/to/file.wxi?>` and `<?foreach var in list?>` loops.

### Intermediate Object Model (`.wixobj`)
The compiler transforms preprocessed XML trees into an intermediate binary or XML format (`WixObject`):
- **Sections (`IntermediateSection`)**: Logical units (`Product`, `Fragment`, `Module`) containing table rows and symbol definitions.
- **Symbols (`Symbol`)**: Typed identifiers declared by a section (e.g. `Component:MainExecutable`, `Directory:INSTALLDIR`).
- **References (`Reference`)**: Unresolved symbol dependencies that must be bound during linking.

### Linker & Symbol Graph Solver
1. **Entry Point Identification**: Begins linking from root sections (`Product` or `Module`).
2. **Graph Resolution**: Traverses all outgoing `Reference` edges, pulling in required fragments from across compiled `.wixobj` files and `.wixlib` libraries.
3. **Standard Action Sequencing**: Automatically injects standard actions (`CostInitialize`, `FileCost`, `CostFinalize`, `InstallValidate`, `InstallFiles`, `RegisterProduct`, `InstallFinalize`) into the sequence tables with canonical order numbers.
4. **Media Binding**: Allocates sequence numbers to all files across `Media` entries, builds embedded or external CAB archives, and embeds them into the database.

### Built-In Internal Consistency Evaluators (ICE)
`msi-rs` eliminates the requirement for external `darice.cub` evaluation on Windows by implementing all **105 official ICE validation rules (`ICE01` through `ICE105`)** natively in Rust (`IceRegistry::with_standard_rules()`), alongside an external `.cub` evaluator (`CubValidator`):
- **`ICE01`–`ICE09`**: System catalogs, circular feature dependencies, column types/nullability (`ICE03`), contiguous file sequences (`ICE04`), media sequence ranges (`ICE05`), unversioned shared files (`ICE06`), fonts (`ICE07`), duplicate component GUIDs (`ICE08`), and keypath validity (`ICE09`).
- **`ICE10`–`ICE39`**: Advertised shortcuts, nested actions, dialog bounds/tab order (`ICE13`, `ICE23`), sequence ordering (`ICE20`, `ICE26`–`ICE28`), merge module dependencies (`ICE25`), cross-component file collisions (`ICE30`), foreign key integrity (`ICE32`), COM/Registry entries (`ICE33`), HKCU profile keypaths (`ICE38`), and summary information (`ICE39`).
- **`ICE40`–`ICE105`**: Reserved filenames (`ICE45`), uppercase public properties (`ICE46`), per-user/per-machine mixing (`ICE57`), upgrade version bounds (`ICE61`), deferred action scheduling (`ICE77`), 32/64-bit component architecture checks (`ICE80`), digital signatures (`ICE81`), WinSxS assemblies (`ICE83`), COM+ (`ICE97`), ODBC (`ICE98`), single-root directory trees (`ICE99`), and patch transform deltas (`ICE105`).

### Decompilation, Harvesting, Patching & Libraries
- **`dark` (Decompiler)**: Reverse-engineers an existing `.msi` package, decompiling CFB streams, tables, and embedded cabinets back into clean WiX source XML (`.wxs`).
- **`heat` (Harvester)**: Recursively scans filesystem directories or registry trees, automatically generating WiX fragments containing `Directory`, `Component`, and `File` elements.
- **`lit` (Library Builder)**: Packs multiple `.wixobj` intermediate files into a single `.wixlib` archive.
- **`torch` & `pyro` (Patching Engine)**: Diffing engine computes binary file deltas using in-memory byte comparison, generates `.wixmst` transforms, and packages differential update packages (`.msp`).
- **`msidb` & `msinfo32` (Windows SDK & System Utilities)**: `msidb` provides command-line database manipulation (`.idt` table import/export, database merging, stream/storage injection/extraction, and transform application), while `msinfo32` generates cross-platform plain-text and XML `.nfo` system summary reports.

---

## 6. Execution Engine & Two-Phase Transaction Lifecycle

The `msi-rs` execution engine replaces `msiexec.exe` with a complete, cross-platform runtime implementing the official Windows Installer two-phase execution lifecycle.

```mermaid
stateDiagram-v2
    [*] --> Uninitialized: msi-cli install /i package.msi

    state "Phase 1: Immediate Execution (Client Context)" as Phase1 {
        Uninitialized --> Prepared: CostInitialize, FileCost, CostFinalize
        note right of Prepared
            - Dynamic Condition Evaluation
            - Disk Costing (statvfs / cluster sizing)
            - Compiles .ibs (Install Script)
            - Compiles .rbs (Rollback Script)
        end note
    }

    state "Privilege Boundary Transition (IPC)" as IPC_Transition {
        Prepared --> WorkerStarted: Elevate via sudo / pkexec / SMJobBless
        WorkerStarted --> WorkerConnected: Establish Unix Socket / Named Pipe
    }

    state "Phase 2: Deferred Execution (Privileged Worker)" as Phase2 {
        WorkerConnected --> Executed: Execute .ibs Actions
        note right of Executed
            - Overwritten files quarantined to .rbf
            - Atomic file moves (.tmp -> final)
            - Directory creation with POSIX modes
            - Registry updates logged to journal
            - Service units installed
        end note
    }

    state "Phase 3: Finalization & Resolution" as Phase3 {
        Executed --> Committed: Success (Commit Actions, Purge .rbf Quarantine)
        Executed --> RolledBack: Failure / Cancel (Reverse .rbs, Restore .rbf)
    }

    Committed --> [*]: Exit Code 0 (ERROR_SUCCESS)
    RolledBack --> [*]: Exit Code 1603 (ERROR_INSTALL_FAILURE)
```

### Two-Phase Execution Model & Typestate Safety
To guarantee that transactions cannot be executed out of order or without proper preparation, `msi-rs` utilizes the **Typestate Pattern**:

```text
Transaction<Uninitialized> -> Transaction<Prepared> -> Transaction<Executed> -> Transaction<Committed> | Transaction<RolledBack>
```

#### Phase 1: Immediate Execution (Client Context)
- Runs without administrative privileges.
- Walks the sequence tables (`InstallExecuteSequence`, `AdminExecuteSequence`).
- Evaluates dynamic action conditions using the `EvaluationContext`.
- Calculates disk space requirements across target volumes via `DiskCostEngine`.
- Generates two synchronized execution scripts:
  1. **`.ibs` (Install Script)**: Ordered operations required to install the software (`ScriptOp::InstallFile`, `ScriptOp::WriteRegistry`, `ScriptOp::CreateDirectory`, `ScriptOp::StartService`).
  2. **`.rbs` (Rollback Script)**: Compensating operations required to restore the system if an error occurs (`RollbackOp::RestoreFile`, `RollbackOp::DeleteFile`, `RollbackOp::RestoreRegistry`, `RollbackOp::StopService`).

#### Phase 2: Deferred Execution (Privileged Worker Context)
- Runs in an isolated, elevated process.
- Receives the compiled scripts over a secure IPC boundary.
- Applies modifications to the physical host filesystem, registry, and service supervisor.

#### Physical Rollback Quarantine (`.rbf`) & Unwinding
- **Quarantine Storage**: Before any existing file on the filesystem is overwritten or modified, the worker moves the original file into a secure quarantine directory as a `.rbf` (Rollback File).
- **Atomic File Staging**: New files are decompressed into temporary files (`.tmp.{uuid}`) within the target directory and atomically renamed to their destination path using filesystem-level atomic rename operations.
- **Rollback Execution**: If any action fails or the user cancels the installation, the engine halts execution and immediately replays the `.rbs` script in **reverse chronological order**. Newly created files and directories are deleted, and quarantined `.rbf` files are restored to their original paths.

### Privileged Worker Boundary, Escalation & IPC

```mermaid
sequenceDiagram
    autonumber
    participant Client as Unprivileged Client (msi-cli / GUI)
    participant Escalator as Privilege Escalator
    participant Worker as Privileged Worker Daemon
    participant FS as Host Filesystem / OS

    Client->>Escalator: Request Elevation (sudo / pkexec / SMJobBless / runas)
    Escalator->>Worker: Spawn Privileged Daemon Process
    Worker->>Client: Connect IPC (Unix Socket / Named Pipe 0600)
    
    Client->>Worker: IpcFrame(ExecuteScript: ibs_script, rbs_script, quarantine_dir)
    activate Worker
    Worker->>FS: Quarantine existing target files -> .rbf
    Worker->>FS: Atomic file write / Registry / Daemon units
    Worker-->>Client: IpcFrame(ProgressUpdate: action, current, total)
    Worker->>Client: IpcFrame(WorkerResponse: Success=true, Code=0)
    deactivate Worker

    alt Installation Succeeded
        Client->>Worker: IpcFrame(CommitScript: purge quarantine_dir)
        Worker->>FS: Delete .rbf quarantine files and .rbs scripts
        Worker-->>Client: IpcFrame(WorkerResponse: Success=true)
    else Error Encountered or User Cancel
        Client->>Worker: IpcFrame(RollbackScript: rbs_script)
        activate Worker
        Worker->>FS: Replay RBS reverse operations
        Worker->>FS: Restore .rbf files from quarantine
        Worker->>FS: Delete newly installed files & dirs
        Worker-->>Client: IpcFrame(WorkerResponse: RolledBack=true, Code=1603)
        deactivate Worker
    end
```

- **IPC Protocol Framing**: Communication over IPC uses a binary framing protocol:
  - 4-Byte Magic Header (`0x4D, 0x53, 0x49, 0x57` - "MSIW").
  - 4-Byte Big-Endian Frame Payload Length.
  - 4-Byte CRC32 Checksum verifying payload data integrity.
  - Serialized message payload (`WorkerIpcMessage`).

### Custom Action Dispatcher & Script Runtimes
`msi-rs` supports all standard MSI Custom Action types:
- **Execution Modes**: In-Script Immediate, Deferred, Rollback, and Commit.
- **Script Engines**:
  - Embedded ECMAScript / JScript interpreter (`JScriptEngine`).
  - Embedded VBScript interpreter (`VBScriptEngine`).
  - Implements the Windows Installer COM Automation `Session` object model (`Session.Property`, `Session.EvaluateCondition`, `Session.Message`, `Session.Mode`).
  - Enforces deterministic fuel/step limits (`DEFAULT_SCRIPT_FUEL = 100,000`) to prevent runaway infinite loops.
- **Native Dynamic Action Loader**:
  - Dynamically loads native libraries (`.so`, `.dylib`, `.dll`) via `dlopen` or `LoadLibraryW`.
  - Executes entry point routines conforming to `UINT __stdcall CustomAction(MSIHANDLE hInstall)`.
  - Emulates core Win32 MSI API handles: `MsiGetPropertyW`, `MsiSetPropertyW`, `MsiProcessMessage`, `MsiCreateRecord`, `MsiRecordGetStringW`, `MsiRecordSetStringW`, `MsiCloseHandle`.
  - Sandboxes native execution inside child processes to isolate memory faults or abort signals from terminating the main installer process.

---

## 7. Cross-Platform OS Translation Layer (`msi-platform`)

Because Windows Installer was designed around Win32 filesystem paths, Windows registry keys, and Windows NT services, `msi-rs` provides an abstraction layer translating these primitives to POSIX and Unix-like operating systems.

```mermaid
graph TD
    subgraph WIN32_PRIMITIVES["Windows Installer Declarations"]
        DIR_KEYS["Standard Directories<br/>[ProgramFilesFolder]<br/>[CommonAppDataFolder]<br/>[DesktopFolder]<br/>[SystemFolder]"]
        REG_KEYS["Registry Table<br/>HKLM\Software\Vendor\App<br/>HKCU\Software\Vendor\App"]
        SVC_KEYS["ServiceInstall / ServiceControl<br/>StartType, ErrorControl, Arguments"]
        SC_KEYS["Shortcut Table<br/>Target, Arguments, Icon, WorkingDir"]
    end

    subgraph PLATFORM_ENGINE["Platform Translation Layer (msi-platform)"]
        PATH_TRANS["Path Resolver<br/>TargetOs: Linux, macOS, FreeBSD, illumos"]
        REG_TRANS["TransactionalPosixStore<br/>MSIR CRC32 Binary Journal, Offline regf,<br/>macOS defaults / dconf Bridges"]
        SVC_TRANS["Host Supervisor Manager<br/>systemd, launchd, rc.d, SMF"]
        DESK_TRANS["Desktop Generator<br/>Freedesktop .desktop & macOS .app Bundles"]
    end

    subgraph NATIVE_SYSTEMS["Native Host Environments"]
        N_PATH["Linux: /opt, /usr/local, ~/.config<br/>macOS: /Applications, ~/Library<br/>FreeBSD: /usr/local, /etc"]
        N_REG["System Store: /var/lib/msi/registry.bin<br/>User Store: ~/.config/msi/registry.bin"]
        N_SVC["Linux: /etc/systemd/system/*.service<br/>macOS: /Library/LaunchDaemons/*.plist<br/>FreeBSD: /usr/local/etc/rc.d/*<br/>illumos: /var/svc/manifest/*"]
        N_DESK["Linux: ~/.local/share/applications/*.desktop<br/>macOS: /Applications/*.app"]
    end

    DIR_KEYS --> PATH_TRANS --> N_PATH
    REG_KEYS --> REG_TRANS --> N_REG
    SVC_KEYS --> SVC_TRANS --> N_SVC
    SC_KEYS --> DESK_TRANS --> N_DESK
```

### Standard Directory Path Translation
The `PathResolver` maps standard Windows directory identifiers based on target operating system conventions:

| Standard Directory ID | Windows Path Equivalent | Linux (FHS / XDG) | macOS (Apple File System) |
| :--- | :--- | :--- | :--- |
| `[ProgramFilesFolder]` | `C:\Program Files (x86)` | `/opt` or `/usr/local` | `/Applications` |
| `[ProgramFiles64Folder]` | `C:\Program Files` | `/opt` or `/usr/local` | `/Applications` |
| `[CommonAppDataFolder]` | `C:\ProgramData` | `/var/lib` | `/Library/Application Support` |
| `[LocalAppDataFolder]` | `C:\Users\<user>\AppData\Local` | `~/.local/share` | `~/Library/Application Support` |
| `[AppDataFolder]` | `C:\Users\<user>\AppData\Roaming` | `~/.config` | `~/Library/Preferences` |
| `[DesktopFolder]` | `C:\Users\<user>\Desktop` | `~/Desktop` | `~/Desktop` |
| `[SystemFolder]` | `C:\Windows\System32` | `/usr/local/lib` | `/usr/local/lib` |

### POSIX Permissions, SDDL Translation & ACLs
- Translates Windows Security Descriptor Definition Language (SDDL) syntax (e.g. `D:(A;;GA;;;BA)(A;;GR;;;WD)`) into POSIX permission modes and Access Control Lists (`AclEntry`).
- Native octal permission modes (`0o755`, `0o644`, `S_ISUID`, `S_ISGID`, `S_ISVTX`) applied via `LiveSecurityApplier`.
- Preserves and restores extended filesystem attributes (`xattr`).

### Service Supervision (systemd, launchd, rc.d, SMF)
`HostSupervisorExecutor` inspects the host operating system and translates MSI `ServiceInstall` and `ServiceControl` rows into native daemon configurations:
- **Linux (`systemd`)**: Generates `.service` unit files with `[Unit]`, `[Service]`, and `[Install]` sections. Manages execution via `systemctl daemon-reload`, `systemctl start`, `systemctl stop`, and `systemctl enable`.
- **macOS (`launchd`)**: Generates Apple Property List (`.plist`) daemon configurations with `Label`, `ProgramArguments`, and `RunAtLoad` dictionaries. Manages execution via `launchctl load`, `launchctl unload`, and `launchctl kickstart`.
- **FreeBSD (`rc.d`)**: Generates `rc.subr` scripts located in `/usr/local/etc/rc.d/`, managing lifecycle via `sysrc` and `service`.
- **illumos / Solaris (`SMF`)**: Generates XML service manifests, importing via `svccfg import` and managing through `svcadm enable` / `disable`.

### Desktop Integration & Launcher Synthesis
- **Freedesktop (`.desktop`)**: Converts MSI `Shortcut` entries into standard XDG `.desktop` files written to `/usr/share/applications` or `~/.local/share/applications`. Automatically extracts embedded icon bitmaps and installs them into the XDG hicolor icon theme hierarchy.
- **macOS (`.app` Bundles)**: Synthesizes fully structured macOS application bundles (`AppName.app/Contents/MacOS/AppName`, `Info.plist`, `Resources/AppIcon.icns`).

### Transactional Registry Emulation & Offline REGF Hives
Because non-Windows operating systems lack a live Win32 kernel registry, `msi-rs` provides deterministic pure-Rust registry backends:
- **Transactional POSIX Store (`platform::registry_store`)**: Length-prefixed binary journal store (`MSIR` magic header with atomic temp-file rename commits) indexing root hives (`HKEY_LOCAL_MACHINE`, `HKEY_CURRENT_USER`, `HKEY_CLASSES_ROOT`, `HKEY_USERS`), subkeys, value names, and typed values (`REG_SZ`, `REG_EXPAND_SZ`, `REG_BINARY`, `REG_DWORD`, `REG_MULTI_SZ`, `REG_QWORD`).
- **Offline Windows `regf` Hive Serializer (`platform::hive::OfflineRegistryHive`)**: Reads and writes binary Windows NT `regf` / `hbin` hive files (`nk` key cells, `lh` subkey lists, `vk` value cells, and inline/out-of-line data cells) directly on disk images without a running Windows kernel.
- **Wine Prefix Text Hive Compatibility (`platform::registry`)**: Parses and emits Wine `system.reg` / `user.reg` text hive files when targeting Wine prefixes, and delegates to native Win32 Registry APIs when compiled for Windows.

---

## 8. User Interface & Presentation Subsystems

The user interface subsystem is architected around a headless, stateful UI engine completely decoupled from graphical or terminal rendering backends.

```mermaid
graph TD
    subgraph HEADLESS_CORE["Headless UI Engine (msi::ui)"]
        ENGINE["UiEngine<br/>State Machine: Dialog Tracking,<br/>Control States, Condition Rules"]
        LAYOUT["Layout & Metric Math<br/>DLU to Pixel Conversion<br/>FontMetrics (Average Char Width, Height)"]
        DISPATCH["Event Dispatcher<br/>ControlCondition & ControlEvent Handling<br/>SpawnDialog, EndDialog, SetProperty"]
    end

    subgraph FRONTENDS["Rendering Frontends"]
        GUI_FRONTEND["msi-gui (Desktop GUI)<br/>ImmediateLayoutMapper & GuiDesktopRuntime"]
        TUI_FRONTEND["TerminalWizard (Terminal TUI)<br/>msi-cli --tui & Raw Terminal Controller"]
    end

    subgraph RENDERING_BACKENDS["Compiled Display Backends (DisplayBackendType)"]
        X11_WIN["NativeWindow Backend<br/>Pure-Rust X11R6 PutImage Window & Event Loop"]
        SOFT["SoftwareFramebuffer Backend<br/>Pure-Rust RGBA SoftwareBuffer & PNG Encoder"]
        TERM_RAW["TerminalTui Backend<br/>ANSI / VT100 Unicode Box Drawing"]
    end

    ENGINE --> LAYOUT
    ENGINE --> DISPATCH
    DISPATCH --> FRONTENDS

    GUI_FRONTEND --> X11_WIN
    GUI_FRONTEND --> SOFT
    TUI_FRONTEND --> TERM_RAW
```

### Headless UI Engine & State Machine
- **State Machine**: Maintains active dialog instances, control runtime states (enabled, disabled, visible, hidden, focused), and text values.
- **Dialog Units (DLU) Translation**: Windows Installer specifies dialog layouts in Dialog Units based on system font metrics. The `FontMetrics` engine accurately translates DLUs to pixel dimensions:

  ```text
  Pixel_X = (DLU_X * AverageCharWidth) / 4
  Pixel_Y = (DLU_Y * FontHeight) / 8
  ```

- **Dynamic Condition & Event Dispatching**: Evaluates `ControlCondition` rules (`Hide`, `Show`, `Enable`, `Disable`) against the active `EvaluationContext`. Evaluates `ControlEvent` actions (`NewDialog`, `SpawnDialog`, `EndDialog`, `SetProperty`, `Reset`).
- **Volume Costing Presentation**: Integrates directly with `DiskCostEngine`, formatting disk requirements for display in `VolumeCostList` controls.

### Desktop Native GUI Runtime (`msi-gui`)
- Powered by `ImmediateLayoutMapper`, `SoftwareBuffer`, and `GuiDesktopRuntime` with zero external C GUI toolkit dependencies.
- Provides WiX style presets out of the box (`WixUI_Mondo`, `WixUI_InstallDir`, `WixUI_FeatureTree`, `WixUI_Minimal`).
- **Compiled Display Backends (`DisplayBackendType`)**:
  - `NativeWindow`: Pure-Rust X11R6 Core Protocol client (`X11Session`) connecting over Unix domain sockets (`/tmp/.X11-unix/X*` or `XQuartz` launchd sockets) or TCP, blitting `SoftwareBuffer` scanlines via `PutImage` and pumping native `Expose`, `KeyPress`, `ButtonPress`, and `DestroyNotify` events.
  - `SoftwareFramebuffer`: Deterministic CPU RGBA rasterizer (`SoftwareBuffer`) supporting `--headless`, `--script-events`, and direct `--screenshot <out.png>` PNG encoding.
  - `TerminalTui`: Interactive ANSI/VT100 terminal wizard fallback when no display server is present.
- **Semantic Accessibility Tree**: Publishes a per-frame `AccessibilityTree` of `AccessibleNode` entries (`AccessibleRole`, pixel bounds, focus, enabled, and checked states) synchronized with keyboard tab navigation.

### Terminal Text Wizard (`TerminalWizard` / `msi-cli --tui`)
- Implemented in `msi::ui::tui::TerminalWizard` and executed via `msi-cli install <package> --tui` (or activated automatically in headless/non-display environments).
- Enables interactive graphical-style installations over SSH sessions or in headless server environments.
- Implements raw-mode terminal management with ANSI/VT100 escape sequences.
- Double-buffered virtual terminal screen (`TerminalBuffer`) with Unicode box-drawing primitives, interactive buttons, input text fields, radio lists, and live action progress bars.
- Protected by `TerminalSafetyGuard` using RAII drop mechanics to ensure the host terminal's raw mode, alternate screen buffer, and cursor visibility are always restored even if a process terminates unexpectedly.

---

## 9. Language Bindings & Foreign Function Interfaces

To allow non-Rust applications to inspect, build, and execute Windows Installer packages, `msi-rs` provides native bindings with strict boundary isolation.

```mermaid
graph TD
    subgraph EXTERNAL_CONSUMERS["External Callers & Ecosystems"]
        C_CALLERS["C / C++ Applications"]
        GO_ZIG["Go / Zig / Swift / C# Runtimes"]
        PY_CALLERS["Python Applications (pip install msi)"]
    end

    subgraph FFI_LAYER["Language Bindings"]
        C_ABI["msi-ffi (C-ABI Shared / Static Lib)<br/>include/msi.h<br/>Opaque Handles: MsiPackageHandle, MsiPackageBuilderHandle<br/>std::panic::catch_unwind Protection"]
        PY_EXT["msi-python (PyO3 Extension Module: _msi)<br/>Classes: ProductVersion, PackageBuilder, Package<br/>Compilation: compile_wix_source, compile_wix_file"]
    end

    subgraph CORE["msi Core Engine"]
        CORE_API["msi::Package / msi::PackageBuilder / msi::wix"]
    end

    C_CALLERS --> C_ABI
    GO_ZIG --> C_ABI
    PY_CALLERS --> PY_EXT

    C_ABI --> CORE_API
    PY_EXT --> CORE_API
```

### C-ABI Shared Library & Win32 `msi.dll` Drop-In (`msi-ffi`)
- **Header File & C-ABI**: Distributed with `include/msi.h`. Exposes heap-allocated structs behind opaque pointer types (`MsiPackageHandle`, `MsiPackageBuilderHandle`, `MsiDatabaseHandle`, `MsiRecordHandle`, `MsiSummaryInfoHandle`, `MsiTransactionHandle`).
- **Win32 `msi.dll` Drop-In Surface (`crates/msi-ffi/src/win32/`)**: Exports `stdcall` / `system` ABI functions matching Microsoft `msi.dll` and Wine (`Makefile.in`, `msi.rc`, `msi.tlb`) for database views, records, streams, summary info, product installation, patching, transforms, source lists, and UI levels.
- **COM / OLE Automation Server (`crates/msi-ffi/src/com/`)**: Implements C-ABI vtables for `IUnknown`, `IDispatch`, `IStorage`, `IStream`, and the `WindowsInstaller.Installer` automation hierarchy (`Installer`, `Session`, `Database`, `View`, `Record`, `SummaryInfo`, `StringList`, `RecordList`, `FeatureInfo`).
- **Panic Boundary Safety**: Every exported `extern "C"` and `extern "system"` function is wrapped in `std::panic::catch_unwind`. Unhandled Rust panics cannot cross the FFI boundary and are safely caught, returning `MSI_ERROR_PANIC (-99)`, `ERROR_INSTALL_FAILURE`, or `HRESULT` failure codes.
- **Return Codes & Memory Lifecycle**: Standard integer error codes (`MSI_SUCCESS`, `MSI_ERROR_NULL_POINTER`, `MSI_ERROR_INVALID_ARGUMENT`). Explicit deallocation functions (`msi_string_free`, `msi_buffer_free`, `msi_package_destroy`, `msi_package_builder_destroy`, `MsiCloseHandle`, `MsiCloseAllHandles`).

### Native Python Extension (`msi-python`)
- Implemented using PyO3, targeting Python 3.9+ with `abi3` wheel compatibility.
- Exposes native classes:
  - `ProductVersion(major, minor, build)`: Version validation and comparison.
  - `PackageBuilder()`: Fluent builder for creating complete `.msi` packages.
  - `Package.open(path)`: Full package inspection, stream listing, table querying, and file extraction.
  - `compile_wix_source(xml)` & `compile_wix_file(path)`: High-performance WiX compilation directly callable from Python automation scripts.
- Includes complete PEP 484 type hints (`__init__.pyi`) and `py.typed` marker.

---

## 10. Design Patterns, Safety Guarantees & Quality Mandates

`msi-rs` enforces strict engineering standards to guarantee memory safety, runtime predictability, and long-term maintainability:

```mermaid
graph LR
    subgraph MANDATES["Engineering Quality Standards"]
        ZERO_PANIC["Zero Panics<br/>No unwrap() / expect()<br/>Explicit Result&lt;T, Error&gt;"]
        STRONG_TYPES["Strong Domain Types<br/>ProductVersion, TableSchema,<br/>FieldValue, SectorId"]
        TYPESTATE["Typestate Transactions<br/>Uninitialized -> Prepared -><br/>Executed -> Committed"]
        UNIFIED_ERR["Unified Error Enum<br/>derive_more (Display, Error)<br/>No anyhow"]
        COVERAGE["100% Doc & Test Coverage<br/>Every struct, enum, function<br/>Fuzz & Matrix Tests"]
    end
```

### 1. Typestate Pattern for Transactions
By modeling the lifecycle stages of an installation transaction as distinct generic types (`Transaction<Uninitialized>`, `Transaction<Prepared>`, `Transaction<Executed>`, `Transaction<Committed>`), invalid operations (such as committing an unprepared script or executing an already rolled-back transaction) are rejected at compile time.

### 2. Zero `unwrap()` and Panic-Free Mandate
The workspace enforces `#![deny(clippy::unwrap_used)]` and `#![deny(clippy::expect_used)]`. All failure modes are explicitly propagated via a unified, strongly-typed `Error` enum implemented with `derive_more`. The usage of untyped error crates like `anyhow` is strictly prohibited.

### 3. Strongly-Typed Domain Modeling
Raw strings and scalar integers are wrapped in domain newtypes (`ProductVersion`, `SectorId`, `MiniSectorId`, `StreamId`, `FieldValue`, `StringPoolId`) to prevent parameter transposition bugs and ensure strict validation at boundaries.

### 4. Continuous Fuzzing & Multi-Platform Matrix Testing
- **Fuzzing Harnesses (`crates/msi/src/qa/fuzz.rs`)**: Continuous property-based and mutation fuzzing targets container parsers (`fuzz_cfbf_parse`), cabinet decompression routines (`fuzz_cab_decompress`), SQL query parsers (`fuzz_sql_query_parse`), and conditional expression evaluators (`fuzz_condition_eval`).
- **Matrix Integration Testing (`crates/msi/src/qa/integration.rs`)**: Automated lifecycle tests verify full install, repair, upgrade, and uninstall sequences across simulated Linux, macOS, FreeBSD, and illumos environments.
- **100% Documentation Coverage**: Every module, type, enum variant, struct field, and function is documented with markdown descriptions, `# Errors` sections, and doc-tests.
