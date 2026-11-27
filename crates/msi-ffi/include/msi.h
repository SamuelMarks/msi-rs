/**
 * @file msi.h
 * @brief C-ABI Foreign Function Interface (FFI) for msi-rs Windows Installer toolkit.
 *
 * Grounded in the Microsoft Windows Installer (MSI) SDK, [MS-CFB], and Cabinet specifications.
 * Allows C, C++, Python, Go, C#, Node.js, and other languages to create, configure, pack,
 * compile, inspect, and extract .msi packages.
 */

#ifndef MSI_RS_FFI_H
#define MSI_RS_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ========================================================================= */
/* Status and Error Codes                                                    */
/* ========================================================================= */

/** @brief Operation completed successfully. */
#define MSI_SUCCESS 0

/** @brief Required pointer argument is NULL. */
#define MSI_ERROR_NULL_POINTER -1

/** @brief Argument failed validation or UTF-8 parsing. */
#define MSI_ERROR_INVALID_ARGUMENT -2

/** @brief Package or relational schema validation failed. */
#define MSI_ERROR_VALIDATION -3

/** @brief Filesystem or stream I/O failure. */
#define MSI_ERROR_IO -4

/** @brief Cabinet archive compression, decompression, or packing failure. */
#define MSI_ERROR_CABINET -5

/** @brief Relational database constraint or catalog violation. */
#define MSI_ERROR_DATABASE -6

/** @brief WiX preprocessor, compiler, or linker evaluation failure. */
#define MSI_ERROR_WIX -7

/** @brief Provided output buffer size is insufficient. */
#define MSI_ERROR_BUFFER_TOO_SMALL -8

/** @brief Unhandled panic intercepted at the FFI boundary. */
#define MSI_ERROR_PANIC -99

/** @brief COM HRESULT error code for invalid/null pointer (0x80004003). */
#ifndef E_POINTER
#define E_POINTER ((int32_t)0x80004003)
#endif

/* ========================================================================= */
/* Compression Algorithms                                                    */
/* ========================================================================= */

/** @brief Uncompressed folder payload. */
#define MSI_COMPRESSION_NONE 0

/** @brief MSZIP (Deflate with 2-byte magic frame). */
#define MSI_COMPRESSION_MSZIP 1

/** @brief Quantum arithmetic entropy compression. */
#define MSI_COMPRESSION_QUANTUM 2

/** @brief LZX compression with sliding window. */
#define MSI_COMPRESSION_LZX 3

/* ========================================================================= */
/* Opaque Handle Types                                                       */
/* ========================================================================= */

/** @brief Opaque handle representing an active package builder. */
typedef struct MsiPackageBuilderHandle MsiPackageBuilderHandle;

/** @brief Opaque handle representing a complete Windows Installer package. */
typedef struct MsiPackageHandle MsiPackageHandle;

/** @brief Opaque handle representing a relational database. */
typedef struct MsiDatabaseHandle MsiDatabaseHandle;

/** @brief Opaque handle representing a database record. */
typedef struct MsiRecordHandle MsiRecordHandle;

/** @brief Opaque handle representing Summary Information stream properties. */
typedef struct MsiSummaryInfoHandle MsiSummaryInfoHandle;

/** @brief Opaque handle representing an atomic multi-package transaction. */
typedef struct MsiTransactionHandle MsiTransactionHandle;

/** @brief Buffer descriptor representing allocated native memory. */
typedef struct MsiBufferHandle {
    /** Pointer to the raw byte buffer. */
    uint8_t* data;
    /** Length of the buffer in bytes. */
    size_t len;
} MsiBufferHandle;

/* ========================================================================= */
/* Diagnostics and Error Inspection                                          */
/* ========================================================================= */

/**
 * @brief Retrieves the status code of the most recent error on the calling thread.
 * @return Numeric status code, or MSI_SUCCESS if no error has occurred.
 */
int32_t msi_get_last_error_code(void);

/**
 * @brief Copies the most recent error description into a caller-supplied buffer.
 * @param buffer Destination UTF-8 character buffer (may be NULL when capacity is 0).
 * @param capacity Capacity of `buffer` in bytes including NUL terminator.
 * @param out_written Optional pointer receiving the required or written byte count.
 * @return MSI_SUCCESS on success, or MSI_ERROR_BUFFER_TOO_SMALL when `capacity` is insufficient.
 */
int32_t msi_get_last_error_message(char* buffer, size_t capacity, size_t* out_written);

/**
 * @brief Resets the thread-local error state to MSI_SUCCESS.
 */
void msi_clear_last_error(void);

/* ========================================================================= */
/* Memory Lifecycle Destructors                                              */
/* ========================================================================= */

/**
 * @brief Frees a package builder handle. Safe no-op if `handle` is NULL.
 * @param handle Builder handle to destroy.
 */
void msi_package_builder_destroy(MsiPackageBuilderHandle* handle);

/**
 * @brief Frees a package handle. Safe no-op if `handle` is NULL.
 * @param handle Package handle to destroy.
 */
void msi_package_destroy(MsiPackageHandle* handle);

/**
 * @brief Frees a database handle. Safe no-op if `handle` is NULL.
 * @param handle Database handle to destroy.
 */
void msi_database_destroy(MsiDatabaseHandle* handle);

/**
 * @brief Frees a record handle. Safe no-op if `handle` is NULL.
 * @param handle Record handle to destroy.
 */
void msi_record_destroy(MsiRecordHandle* handle);

/**
 * @brief Frees a summary info handle. Safe no-op if `handle` is NULL.
 * @param handle Summary info handle to destroy.
 */
void msi_summary_info_destroy(MsiSummaryInfoHandle* handle);

/**
 * @brief Frees a transaction handle. Safe no-op if `handle` is NULL.
 * @param handle Transaction handle to destroy.
 */
void msi_transaction_destroy(MsiTransactionHandle* handle);

/**
 * @brief Frees a null-terminated C string allocated by the library. Safe no-op if `ptr` is NULL.
 * @param ptr String pointer to free.
 */
void msi_string_free(char* ptr);

/**
 * @brief Frees a byte buffer allocated by the library. Safe no-op if `ptr` is NULL or `len` is 0.
 * @param ptr Buffer pointer to free.
 * @param len Buffer length in bytes.
 */
void msi_buffer_free(uint8_t* ptr, size_t len);

/* ========================================================================= */
/* Package Builder API                                                       */
/* ========================================================================= */

/**
 * @brief Constructs a new package builder instance.
 * @param product_name Null-terminated UTF-8 product name string.
 * @param manufacturer Null-terminated UTF-8 manufacturer name string.
 * @param ver_major Major version component (0..255).
 * @param ver_minor Minor version component (0..255).
 * @param ver_build Build version component (0..65535).
 * @param product_code Null-terminated ProductCode GUID in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` format.
 * @param out_builder Output pointer receiving the allocated builder handle.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_create(
    const char* product_name,
    const char* manufacturer,
    uint8_t ver_major,
    uint8_t ver_minor,
    uint16_t ver_build,
    const char* product_code,
    MsiPackageBuilderHandle** out_builder
);

/**
 * @brief Sets the product name on the builder.
 * @param builder Target package builder handle.
 * @param name Null-terminated UTF-8 product name string.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_product_name(MsiPackageBuilderHandle* builder, const char* name);

/**
 * @brief Sets the manufacturer name on the builder.
 * @param builder Target package builder handle.
 * @param manufacturer Null-terminated UTF-8 manufacturer name string.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_manufacturer(MsiPackageBuilderHandle* builder, const char* manufacturer);

/**
 * @brief Sets the product version on the builder.
 * @param builder Target package builder handle.
 * @param ver_major Major version component (0..255).
 * @param ver_minor Minor version component (0..255).
 * @param ver_build Build version component (0..65535).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_version(
    MsiPackageBuilderHandle* builder,
    uint8_t ver_major,
    uint8_t ver_minor,
    uint16_t ver_build
);

/**
 * @brief Sets the ProductCode GUID on the builder.
 * @param builder Target package builder handle.
 * @param product_code Null-terminated ProductCode GUID string.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_product_code(MsiPackageBuilderHandle* builder, const char* product_code);

/**
 * @brief Sets the UpgradeCode GUID on the builder.
 * @param builder Target package builder handle.
 * @param upgrade_code Null-terminated UpgradeCode GUID string.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_upgrade_code(
    MsiPackageBuilderHandle* builder,
    const char* upgrade_code
);

/**
 * @brief Sets the target processor architecture on the builder (`"x86"`, `"x64"`, `"arm"`, `"arm64"`, `"ia64"`, `"neutral"`).
 * @param builder Target package builder handle.
 * @param arch Null-terminated UTF-8 processor architecture identifier.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_architecture(
    MsiPackageBuilderHandle* builder,
    const char* arch
);

/**
 * @brief Sets the minimum Windows Installer schema version (`PID_PAGECOUNT`) on the builder.
 * @param builder Target package builder handle.
 * @param installer_version Minimum schema version integer (e.g. 200 or 500).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_set_installer_version(
    MsiPackageBuilderHandle* builder,
    int32_t installer_version
);

/**
 * @brief Adds a property to the package's `Property` table.
 * @param builder Target package builder handle.
 * @param name Null-terminated UTF-8 property identifier.
 * @param value Null-terminated UTF-8 property string value.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_property(
    MsiPackageBuilderHandle* builder,
    const char* name,
    const char* value
);

/**
 * @brief Adds a directory definition to the package's `Directory` table.
 * @param builder Target package builder handle.
 * @param dir_id Null-terminated Directory primary key identifier.
 * @param parent_id Optional null-terminated parent Directory key (or NULL for root `TARGETDIR`).
 * @param default_dir Null-terminated `DefaultDir` short/long name specification.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_directory(
    MsiPackageBuilderHandle* builder,
    const char* dir_id,
    const char* parent_id,
    const char* default_dir
);

/**
 * @brief Adds a component definition to the package's `Component` table.
 * @param builder Target package builder handle.
 * @param comp_id Null-terminated Component primary key identifier.
 * @param comp_guid Optional null-terminated ComponentId GUID (or NULL).
 * @param dir_id Null-terminated target Directory identifier.
 * @param attributes Component bitmask attributes (`msidbComponentAttributes*`).
 * @param condition Optional null-terminated install condition expression (or NULL).
 * @param keypath Optional null-terminated KeyPath resource identifier (or NULL).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_component(
    MsiPackageBuilderHandle* builder,
    const char* comp_id,
    const char* comp_guid,
    const char* dir_id,
    int16_t attributes,
    const char* condition,
    const char* keypath
);

/**
 * @brief Adds a feature definition to the package's `Feature` table.
 * @param builder Target package builder handle.
 * @param feat_id Null-terminated Feature primary key identifier.
 * @param parent_id Optional null-terminated parent Feature identifier (or NULL).
 * @param title Optional null-terminated user-visible feature title (or NULL).
 * @param description Optional null-terminated feature description (or NULL).
 * @param display UI display order integer.
 * @param level Install level threshold (`1` for default installation).
 * @param dir_id Optional null-terminated configurable Directory identifier (or NULL).
 * @param attributes Feature bitmask attributes (`msidbFeatureAttributes*`).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_feature(
    MsiPackageBuilderHandle* builder,
    const char* feat_id,
    const char* parent_id,
    const char* title,
    const char* description,
    int16_t display,
    int16_t level,
    const char* dir_id,
    int16_t attributes
);

/**
 * @brief Links a feature to a component in the `FeatureComponents` table.
 * @param builder Target package builder handle.
 * @param feat_id Null-terminated Feature identifier.
 * @param comp_id Null-terminated Component identifier.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_feature_component(
    MsiPackageBuilderHandle* builder,
    const char* feat_id,
    const char* comp_id
);

/**
 * @brief Adds a file definition to the `File` table.
 * @param builder Target package builder handle.
 * @param file_id Null-terminated File primary key identifier.
 * @param comp_id Null-terminated owning Component identifier.
 * @param file_name Null-terminated `ShortName|LongName` file name specification.
 * @param file_size Uncompressed file size in bytes.
 * @param version Optional null-terminated file version string (or NULL).
 * @param language Optional null-terminated LCID language string (or NULL).
 * @param attributes File bitmask attributes (`msidbFileAttributes*`).
 * @param sequence 1-based media sequence number.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_file(
    MsiPackageBuilderHandle* builder,
    const char* file_id,
    const char* comp_id,
    const char* file_name,
    uint32_t file_size,
    const char* version,
    const char* language,
    int16_t attributes,
    int16_t sequence
);

/**
 * @brief Adds a media entry to the `Media` table.
 * @param builder Target package builder handle.
 * @param disk_id 1-based media disk identifier.
 * @param last_sequence Highest file sequence number stored on this media entry.
 * @param disk_prompt Optional null-terminated disk prompt string (or NULL).
 * @param cabinet Optional null-terminated cabinet name such as `"#cab1.cab"` (or NULL).
 * @param volume_label Optional null-terminated volume label (or NULL).
 * @param source Optional null-terminated media source property name (or NULL).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_media(
    MsiPackageBuilderHandle* builder,
    int16_t disk_id,
    uint32_t last_sequence,
    const char* disk_prompt,
    const char* cabinet,
    const char* volume_label,
    const char* source
);

/**
 * @brief Injects an embedded cabinet archive stream into the package.
 * @param builder Target package builder handle.
 * @param cab_name Null-terminated stream name (e.g. `"#cab1.cab"` or `"cab1.cab"`).
 * @param cab_data Pointer to raw `.cab` archive bytes.
 * @param cab_len Length of `cab_data` in bytes.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_add_embedded_cabinet(
    MsiPackageBuilderHandle* builder,
    const char* cab_name,
    const uint8_t* cab_data,
    size_t cab_len
);

/**
 * @brief Automatically hashes files from disk, compresses them into an embedded cabinet,
 * and populates `File`, `MsiFileHash`, `Media`, and cabinet streams.
 * @param builder Target package builder handle.
 * @param source_paths Array of `file_count` null-terminated source file paths on disk.
 * @param target_file_ids Array of `file_count` null-terminated `File` table primary keys.
 * @param component_ids Array of `file_count` null-terminated owning `Component` identifiers.
 * @param file_count Number of files in `source_paths`, `target_file_ids`, and `component_ids`.
 * @param compression_type Compression codec selector (`MSI_COMPRESSION_*`).
 * @param cabinet_name Null-terminated embedded cabinet name (e.g. `"#cab1.cab"`).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_pack_files_from_disk(
    MsiPackageBuilderHandle* builder,
    const char** source_paths,
    const char** target_file_ids,
    const char** component_ids,
    size_t file_count,
    int32_t compression_type,
    const char* cabinet_name
);

/**
 * @brief Validates and compiles the builder into an immutable `MsiPackageHandle`.
 * @param builder Target package builder handle.
 * @param out_package Output pointer receiving the compiled package handle.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_builder_build(
    MsiPackageBuilderHandle* builder,
    MsiPackageHandle** out_package
);

/* ========================================================================= */
/* Package Serialization and Inspection                                      */
/* ========================================================================= */

/**
 * @brief Saves a compiled package to a `.msi` file on disk.
 * @param package Compiled package handle.
 * @param output_path Null-terminated destination filesystem path.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_save(const MsiPackageHandle* package, const char* output_path);

/**
 * @brief Serializes the package into an allocated in-memory Compound File Binary buffer.
 * The returned buffer must be released via `msi_buffer_free(*out_bytes, *out_len)`.
 * @param package Compiled package handle.
 * @param out_bytes Output pointer receiving the allocated byte buffer.
 * @param out_len Output pointer receiving the buffer length in bytes.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_to_bytes(
    const MsiPackageHandle* package,
    uint8_t** out_bytes,
    size_t* out_len
);

/**
 * @brief Opens and parses an existing `.msi` file from disk.
 * @param path Null-terminated filesystem path to the `.msi` file.
 * @param out_package Output pointer receiving the loaded package handle.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_open(const char* path, MsiPackageHandle** out_package);

/**
 * @brief Queries a string property value from the package's `Property` table or metadata.
 * @param package Loaded package handle.
 * @param property_name Null-terminated property identifier to query.
 * @param buffer Destination UTF-8 character buffer (may be NULL when `capacity` is 0).
 * @param capacity Capacity of `buffer` in bytes including NUL terminator.
 * @param out_written Optional pointer receiving the required or written byte count.
 * @return MSI_SUCCESS on success, MSI_ERROR_BUFFER_TOO_SMALL if `capacity` is insufficient, or a negative error code.
 */
int32_t msi_package_get_property(
    const MsiPackageHandle* package,
    const char* property_name,
    char* buffer,
    size_t capacity,
    size_t* out_written
);

/**
 * @brief Extracts all files from an embedded cabinet stream into a local destination directory,
 * rejecting path traversal (`..`, drive prefixes, absolute paths, and symlink escapes).
 * @param package Loaded package handle.
 * @param cabinet_name Null-terminated embedded cabinet stream name (e.g. `"#cab1.cab"`).
 * @param dest_dir Null-terminated destination root directory path on disk.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_package_extract_cabinet(
    const MsiPackageHandle* package,
    const char* cabinet_name,
    const char* dest_dir
);

/* ========================================================================= */
/* WiX Compiler Pipeline                                                     */
/* ========================================================================= */

/**
 * @brief Compiles a WiX XML source string directly to an `.msi` file on disk.
 * @param wxs_content Null-terminated UTF-8 WiX XML source string.
 * @param output_msi_path Null-terminated destination `.msi` file path.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_compile_wix_source(const char* wxs_content, const char* output_msi_path);

/**
 * @brief Compiles a WiX XML source string to an `.msi` file targeting an optional processor architecture.
 * @param wxs_content Null-terminated UTF-8 WiX XML source string.
 * @param output_msi_path Null-terminated destination `.msi` file path.
 * @param arch Optional null-terminated target processor architecture (or NULL for default).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_compile_wix_source_with_arch(
    const char* wxs_content,
    const char* output_msi_path,
    const char* arch
);

/**
 * @brief Compiles a WiX XML `.wxs` file from disk directly to an `.msi` file.
 * @param wxs_path Null-terminated path to the input `.wxs` file.
 * @param output_msi_path Null-terminated destination `.msi` file path.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_compile_wix_file(const char* wxs_path, const char* output_msi_path);

/**
 * @brief Compiles a WiX XML `.wxs` file to an `.msi` file targeting an optional processor architecture.
 * @param wxs_path Null-terminated path to the input `.wxs` file.
 * @param output_msi_path Null-terminated destination `.msi` file path.
 * @param arch Optional null-terminated target processor architecture (or NULL for default).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_compile_wix_file_with_arch(
    const char* wxs_path,
    const char* output_msi_path,
    const char* arch
);

/* ========================================================================= */
/* Multi-Package Transaction & Chaining API                                  */
/* ========================================================================= */

/**
 * @brief Begins a new Windows Installer atomic multi-package transaction (`MsiBeginTransaction`).
 * @param name Null-terminated transaction identifier or name.
 * @param out_handle Output pointer receiving the allocated transaction handle.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_begin_transaction(const char* name, MsiTransactionHandle** out_handle);

/**
 * @brief Allows a child installation session to join the active transaction boundary (`MsiJoinTransaction`).
 * @param handle Active transaction handle.
 * @param session_id Null-terminated session identifier.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_join_transaction(MsiTransactionHandle* handle, const char* session_id);

/**
 * @brief Installs a child package within an active transaction session (`MsiInstallProduct`).
 * @param handle Active transaction handle.
 * @param package_path Null-terminated path or stream specifier for the child `.msi` file.
 * @param command_line Optional null-terminated public properties string (or NULL).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_install_product(
    MsiTransactionHandle* handle,
    const char* package_path,
    const char* command_line
);

/**
 * @brief Queries the installation state of a product or family (`MsiQueryProductState`).
 * @param handle Active transaction handle.
 * @param product_code Null-terminated product or upgrade GUID.
 * @param out_state Output pointer receiving the standard `INSTALLSTATE_*` numeric code.
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_query_product_state(
    const MsiTransactionHandle* handle,
    const char* product_code,
    int32_t* out_state
);

/**
 * @brief Commits or rolls back all nested installations within the transaction (`MsiEndTransaction`).
 * @param handle Active transaction handle.
 * @param commit Non-zero to commit all installations, 0 to roll back.
 * @param out_exit_code Output pointer receiving the Win32 return code (`0` success, `1603` rollback).
 * @return MSI_SUCCESS on success, or a negative `MSI_ERROR_*` code on failure.
 */
int32_t msi_end_transaction(
    MsiTransactionHandle* handle,
    int32_t commit,
    uint32_t* out_exit_code
);

/* ========================================================================= */
/* COM Structured Storage (IStorage) C-ABI                                   */
/* ========================================================================= */

/** @brief Opaque COM `IStorage` interface handle (guarded if `objidl.h` is already included). */
#ifndef __IStorage_INTERFACE_DEFINED__
typedef struct IStorage IStorage;
#endif

/**
 * @brief Creates a new COM `IStorage` instance wrapping a CFB reader from memory.
 * @param data Pointer to the Compound File Binary memory buffer.
 * @param len Length of `data` in bytes.
 * @param ppstg Output pointer receiving the allocated `IStorage` interface pointer.
 * @return `S_OK` (`0`) on success, `E_POINTER` on null pointer, or `STG_E_*` / `E_FAIL` on parse error.
 */
int32_t msi_create_storage_from_memory(
    const uint8_t* data,
    size_t len,
    IStorage** ppstg
);

/* ========================================================================= */
/* Win32 Windows Installer (Msi*) C-ABI Entry Points                         */
/* ========================================================================= */

#ifndef MSI_WINAPI
#if defined(_WIN32) || defined(__CYGWIN__)
/** @brief Platform calling convention (`__stdcall` on Win32, default C ABI on POSIX). */
#define MSI_WINAPI __stdcall
#else
/** @brief Platform calling convention (`__stdcall` on Win32, default C ABI on POSIX). */
#define MSI_WINAPI
#endif
#endif

#ifndef MSI_MSIHANDLE_DEFINED
#define MSI_MSIHANDLE_DEFINED
/** @brief 32-bit Windows Installer handle (`MSIHANDLE`). */
typedef uint32_t MSIHANDLE;
#endif

/**
 * @brief Opens a database file for data access (ANSI).
 * @param szDatabasePath Null-terminated ANSI path to the `.msi` database file.
 * @param szPersist Persistence mode constant (`MSIDBOPEN_*`) or output path pointer.
 * @param phDatabase Output pointer receiving the allocated database `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or a Win32 error code on failure.
 */
uint32_t MSI_WINAPI MsiOpenDatabaseA(const char* szDatabasePath, const char* szPersist, MSIHANDLE* phDatabase);

/**
 * @brief Opens a database file for data access (UTF-16LE).
 * @param szDatabasePath Null-terminated UTF-16LE path to the `.msi` database file.
 * @param szPersist Persistence mode constant (`MSIDBOPEN_*`) or UTF-16LE output path pointer.
 * @param phDatabase Output pointer receiving the allocated database `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or a Win32 error code on failure.
 */
uint32_t MSI_WINAPI MsiOpenDatabaseW(const uint16_t* szDatabasePath, const uint16_t* szPersist, MSIHANDLE* phDatabase);

/**
 * @brief Finalizes and commits pending changes to a database.
 * @param hDatabase Open database `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE` / persistence error code.
 */
uint32_t MSI_WINAPI MsiDatabaseCommit(MSIHANDLE hDatabase);

/**
 * @brief Prepares a SQL database query and creates a view handle (ANSI).
 * @param hDatabase Open database `MSIHANDLE`.
 * @param szQuery Null-terminated ANSI SQL query string.
 * @param phView Output pointer receiving the allocated view `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_BAD_QUERY_SYNTAX` / `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiDatabaseOpenViewA(MSIHANDLE hDatabase, const char* szQuery, MSIHANDLE* phView);

/**
 * @brief Prepares a SQL database query and creates a view handle (UTF-16LE).
 * @param hDatabase Open database `MSIHANDLE`.
 * @param szQuery Null-terminated UTF-16LE SQL query string.
 * @param phView Output pointer receiving the allocated view `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_BAD_QUERY_SYNTAX` / `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiDatabaseOpenViewW(MSIHANDLE hDatabase, const uint16_t* szQuery, MSIHANDLE* phView);

/**
 * @brief Executes a prepared SQL view query using optional bound parameter record values.
 * @param hView Open view `MSIHANDLE`.
 * @param hRecord Optional parameter record `MSIHANDLE` supplying `?` tokens (`0` if none).
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_FUNCTION_FAILED` / `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiViewExecute(MSIHANDLE hView, MSIHANDLE hRecord);

/**
 * @brief Fetches the next sequential record from an executed view.
 * @param hView Executed view `MSIHANDLE`.
 * @param phRecord Output pointer receiving the fetched record `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`), `ERROR_NO_MORE_ITEMS` (`259`) at end, or error code.
 */
uint32_t MSI_WINAPI MsiViewFetch(MSIHANDLE hView, MSIHANDLE* phRecord);

/**
 * @brief Releases the active result set for an executed view so it can be re-executed.
 * @param hView Open view `MSIHANDLE`.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiViewClose(MSIHANDLE hView);

/**
 * @brief Creates a new record object with the requested number of fields (excluding field 0).
 * @param cParams Maximum 1-based field count (`0..=65535`).
 * @return Allocated record `MSIHANDLE`, or `0` on failure.
 */
MSIHANDLE MSI_WINAPI MsiCreateRecord(uint32_t cParams);

/**
 * @brief Sets a record field to a 32-bit signed integer value.
 * @param hRecord Open record `MSIHANDLE`.
 * @param iField Field index (`0` for format template, `1..=cParams` for data fields).
 * @param iValue Integer value to store (`MSI_NULL_INTEGER` clears the field to NULL).
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE` / `ERROR_INVALID_PARAMETER`.
 */
uint32_t MSI_WINAPI MsiRecordSetInteger(MSIHANDLE hRecord, uint32_t iField, int32_t iValue);

/**
 * @brief Returns the 32-bit integer value stored in a record field.
 * @param hRecord Open record `MSIHANDLE`.
 * @param iField Field index to read.
 * @return Stored integer value, or `MSI_NULL_INTEGER` (`0x80000000`) if NULL, non-numeric, or invalid.
 */
int32_t MSI_WINAPI MsiRecordGetInteger(MSIHANDLE hRecord, uint32_t iField);

/**
 * @brief Sets a record field to an ANSI string value.
 * @param hRecord Open record `MSIHANDLE`.
 * @param iField Field index to update.
 * @param szValue Optional null-terminated ANSI string (NULL or `""` sets the field to NULL).
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiRecordSetStringA(MSIHANDLE hRecord, uint32_t iField, const char* szValue);

/**
 * @brief Sets a record field to a UTF-16LE string value.
 * @param hRecord Open record `MSIHANDLE`.
 * @param iField Field index to update.
 * @param szValue Optional null-terminated UTF-16LE string (NULL or empty sets the field to NULL).
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE`.
 */
uint32_t MSI_WINAPI MsiRecordSetStringW(MSIHANDLE hRecord, uint32_t iField, const uint16_t* szValue);

/**
 * @brief Closes an open installation handle of any kind.
 * @param hAny Open `MSIHANDLE` to close.
 * @return Win32 `ERROR_SUCCESS` (`0`) on success, or `ERROR_INVALID_HANDLE` (`6`) if invalid.
 */
uint32_t MSI_WINAPI MsiCloseHandle(MSIHANDLE hAny);

/**
 * @brief Closes all open installation handles owned by the calling thread.
 * @return Number of handles that remained open prior to cleanup (`0` when clean).
 */
uint32_t MSI_WINAPI MsiCloseAllHandles(void);

#ifdef __cplusplus
}
#endif

#endif /* MSI_RS_FFI_H */
