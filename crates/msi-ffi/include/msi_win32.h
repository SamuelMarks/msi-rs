/**
 * @file msi_win32.h
 * @brief Complete Win32 `Msi*` (`msiquery.h` / `msi.h`) and COM `Dll*` Drop-In Compatibility Header for `msi-ffi`.
 *
 * Declares all 301 exported Win32 `stdcall` (`MSI_WINAPI`) and COM server symbols implemented by `msi-ffi`.
 */

#ifndef MSI_RS_WIN32_COMPAT_H
#define MSI_RS_WIN32_COMPAT_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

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
 * @brief 128-bit Globally Unique Identifier binary layout compatible with Win32 `GUID` / `IID` / `CLSID`.
 */
typedef struct MSI_GUID {
    uint32_t Data1;      /**< First 32-bit timestamp/random component. */
    uint16_t Data2;      /**< Middle 16-bit component. */
    uint16_t Data3;      /**< High 16-bit version/time component. */
    uint8_t Data4[8];    /**< Final 8-byte clock-sequence and node array. */
} MSI_GUID;

/**
 * @brief 128-bit MD5 file hash descriptor populated by `MsiGetFileHashA` and `MsiGetFileHashW`.
 */
typedef struct MSI_FILEHASHINFO {
    uint32_t dwFileHashInfoSize; /**< Structure byte size (`sizeof(MSI_FILEHASHINFO)` == 20). */
    uint32_t dwData[4];          /**< Four 32-bit little-endian MD5 digest words. */
} MSI_FILEHASHINFO;

/**
 * @brief Shared library version structure populated by `DllGetVersion`.
 */
typedef struct MSI_DLLVERSIONINFO {
    uint32_t cbSize;         /**< Structure byte size (`sizeof(MSI_DLLVERSIONINFO)` == 20). */
    uint32_t dwMajorVersion; /**< Major library version. */
    uint32_t dwMinorVersion; /**< Minor library version. */
    uint32_t dwBuildNumber;  /**< Build version number. */
    uint32_t dwPlatformID;   /**< `DLLVER_PLATFORM_*` identifier. */
} MSI_DLLVERSIONINFO;

#ifndef __IDispatch_INTERFACE_DEFINED__
#define __IDispatch_INTERFACE_DEFINED__
/** @brief Opaque COM `IDispatch` automation interface forward declaration. */
typedef struct IDispatch IDispatch;
#endif

/**
 * @brief External ANSI UI message callback signature (`INSTALLUI_HANDLERA`).
 * @param pvContext Application-defined context pointer supplied to `MsiSetExternalUIA`.
 * @param iMessageType Packed `INSTALLMESSAGE_*` kind and `MB_*` dialog flags.
 * @param szMessage Null-terminated ANSI message text.
 * @return Win32 dialog button response (`IDOK`, `IDCANCEL`, `IDABORT`, or `0` for default handling).
 */
typedef int32_t (MSI_WINAPI *MsiInstallUIHandlerA)(void* pvContext, uint32_t iMessageType, const char* szMessage);

/**
 * @brief External UTF-16LE UI message callback signature (`INSTALLUI_HANDLERW`).
 * @param pvContext Application-defined context pointer supplied to `MsiSetExternalUIW`.
 * @param iMessageType Packed `INSTALLMESSAGE_*` kind and `MB_*` dialog flags.
 * @param szMessage Null-terminated UTF-16LE message text.
 * @return Win32 dialog button response (`IDOK`, `IDCANCEL`, `IDABORT`, or `0` for default handling).
 */
typedef int32_t (MSI_WINAPI *MsiInstallUIHandlerW)(void* pvContext, uint32_t iMessageType, const uint16_t* szMessage);

/**
 * @brief External record-based UI message callback signature (`INSTALLUI_HANDLER_RECORD`).
 * @param pvContext Application-defined context pointer supplied to `MsiSetExternalUIRecord`.
 * @param iMessageType Packed `INSTALLMESSAGE_*` kind and `MB_*` dialog flags.
 * @param hRecord Message record `MSIHANDLE` owned by the installer during callback execution.
 * @return Win32 dialog button response (`IDOK`, `IDCANCEL`, `IDABORT`, or `0` for default handling).
 */
typedef int32_t (MSI_WINAPI *MsiInstallUIHandlerRecord)(void* pvContext, uint32_t iMessageType, MSIHANDLE hRecord);

/**
 * @brief Determines whether the DLL that implements this function is in use.
 * @return COM `HRESULT` status code (`S_OK` == `0` on success, negative on failure).
 */
int32_t MSI_WINAPI DllCanUnloadNow(void);

/**
 * @brief Retrieves the class object from a DLL object handler or object application.
 * @param rclsid Pointer to the 128-bit COM interface or class identifier `rclsid`.
 * @param riid Pointer to the 128-bit COM interface or class identifier `riid`.
 * @param ppv Output pointer `ppv` receiving the requested interface or context pointer.
 * @return COM `HRESULT` status code (`S_OK` == `0` on success, negative on failure).
 */
int32_t MSI_WINAPI DllGetClassObject(const MSI_GUID* rclsid, const MSI_GUID* riid, void** ppv);

/**
 * @brief Retrieves the version information of this DLL.
 * @param pdvi In/out pointer `pdvi` to the `MSI_DLLVERSIONINFO` version descriptor.
 * @return COM `HRESULT` status code (`S_OK` == `0` on success, negative on failure).
 */
int32_t MSI_WINAPI DllGetVersion(MSI_DLLVERSIONINFO* pdvi);

/**
 * @brief Instructs a DLL to create its registry entries for all classes supported in this DLL.
 * @return COM `HRESULT` status code (`S_OK` == `0` on success, negative on failure).
 */
int32_t MSI_WINAPI DllRegisterServer(void);

/**
 * @brief Instructs a DLL to remove its registry entries for all classes supported in this DLL.
 * @return COM `HRESULT` status code (`S_OK` == `0` on success, negative on failure).
 */
int32_t MSI_WINAPI DllUnregisterServer(void);

/**
 * @brief Maps a single member and an optional set of argument names to a corresponding set of integer DISPIDs.
 * @param this Opaque window, automation, callback context, or transaction pointer `this`.
 * @param riid Pointer to the 128-bit COM interface or class identifier `riid`.
 * @param rgszNames In/out or output pointer `rgszNames` of type `uint16_t**`.
 * @param cNames Numeric control flag, index, or state parameter `cNames` (`uint32_t`).
 * @param lcid Numeric control flag, index, or state parameter `lcid` (`uint32_t`).
 * @param rgDispId In/out or output pointer `rgDispId` of type `int32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI IDispatch_GetIDsOfNames(IDispatch* this, const MSI_GUID* riid, uint16_t** rgszNames, uint32_t cNames, uint32_t lcid, int32_t* rgDispId);

/**
 * @brief Provides access to properties and methods exposed by an object.
 * @param this Opaque window, automation, callback context, or transaction pointer `this`.
 * @param dispIdMember Numeric control flag, index, or state parameter `dispIdMember` (`int32_t`).
 * @param riid Pointer to the 128-bit COM interface or class identifier `riid`.
 * @param lcid Numeric control flag, index, or state parameter `lcid` (`uint32_t`).
 * @param wFlags Numeric control flag, index, or state parameter `wFlags` (`uint16_t`).
 * @param pDispParams Opaque window, automation, callback context, or transaction pointer `pDispParams`.
 * @param pVarResult Opaque window, automation, callback context, or transaction pointer `pVarResult`.
 * @param pExcepInfo Opaque window, automation, callback context, or transaction pointer `pExcepInfo`.
 * @param puArgErr In/out or output pointer `puArgErr` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI IDispatch_Invoke(IDispatch* this, int32_t dispIdMember, const MSI_GUID* riid, uint32_t lcid, uint16_t wFlags, void* pDispParams, void* pVarResult, void* pExcepInfo, uint32_t* puArgErr);

/**
 * @brief (Stub) Legacy cached packages migration.
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param szPreflightCheck Null-terminated ANSI string parameter `szPreflightCheck`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI Migrate10CachedPackagesA(const char* szProductCode, const char* szUserSid, const char* szPreflightCheck, uint32_t dwReserved);

/**
 * @brief Migrates cached packages from Windows Installer 1.0 format.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param szPreflightCheck Null-terminated UTF-16LE string parameter `szPreflightCheck`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI Migrate10CachedPackagesW(const uint16_t* szProductCode, const uint16_t* szUserSid, const uint16_t* szPreflightCheck, uint32_t dwReserved);

/**
 * @brief Advertises a product using an ANSI package path.
 * @param sz_package_path Null-terminated ANSI string parameter `sz_package_path`.
 * @param sz_script_info Null-terminated ANSI string parameter `sz_script_info`.
 * @param sz_transforms Null-terminated ANSI string parameter `sz_transforms`.
 * @param lgid_language Numeric control flag, index, or state parameter `lgid_language` (`uint16_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseProductA(const char* sz_package_path, const char* sz_script_info, const char* sz_transforms, uint16_t lgid_language);

/**
 * @brief Advertises a product with advanced options (ANSI).
 * @param sz_package_path Null-terminated ANSI string parameter `sz_package_path`.
 * @param sz_script_info Null-terminated ANSI string parameter `sz_script_info`.
 * @param sz_transforms Null-terminated ANSI string parameter `sz_transforms`.
 * @param lgid_language Numeric control flag, index, or state parameter `lgid_language` (`uint16_t`).
 * @param dw_platform Numeric control flag, index, or state parameter `dw_platform` (`uint32_t`).
 * @param dw_options Numeric control flag, index, or state parameter `dw_options` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseProductExA(const char* sz_package_path, const char* sz_script_info, const char* sz_transforms, uint16_t lgid_language, uint32_t dw_platform, uint32_t dw_options);

/**
 * @brief Advertises a product with advanced options (Unicode).
 * @param sz_package_path Null-terminated UTF-16LE string parameter `sz_package_path`.
 * @param sz_script_info Null-terminated UTF-16LE string parameter `sz_script_info`.
 * @param sz_transforms Null-terminated UTF-16LE string parameter `sz_transforms`.
 * @param lgid_language Numeric control flag, index, or state parameter `lgid_language` (`uint16_t`).
 * @param dw_platform Numeric control flag, index, or state parameter `dw_platform` (`uint32_t`).
 * @param dw_options Numeric control flag, index, or state parameter `dw_options` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseProductExW(const uint16_t* sz_package_path, const uint16_t* sz_script_info, const uint16_t* sz_transforms, uint16_t lgid_language, uint32_t dw_platform, uint32_t dw_options);

/**
 * @brief Advertises a product using a Unicode package path.
 * @param sz_package_path Null-terminated UTF-16LE string parameter `sz_package_path`.
 * @param sz_script_info Null-terminated UTF-16LE string parameter `sz_script_info`.
 * @param sz_transforms Null-terminated UTF-16LE string parameter `sz_transforms`.
 * @param lgid_language Numeric control flag, index, or state parameter `lgid_language` (`uint16_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseProductW(const uint16_t* sz_package_path, const uint16_t* sz_script_info, const uint16_t* sz_transforms, uint16_t lgid_language);

/**
 * @brief Advertises a script using an ANSI file path.
 * @param sz_script_file Null-terminated ANSI string parameter `sz_script_file`.
 * @param dw_flags Numeric control flag, index, or state parameter `dw_flags` (`uint32_t`).
 * @param ph_reg_data Output pointer `ph_reg_data` receiving the requested interface or context pointer.
 * @param f_remove_items Numeric control flag, index, or state parameter `f_remove_items` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseScriptA(const char* sz_script_file, uint32_t dw_flags, void** ph_reg_data, int32_t f_remove_items);

/**
 * @brief Advertises a script using a Unicode file path.
 * @param sz_script_file Null-terminated UTF-16LE string parameter `sz_script_file`.
 * @param dw_flags Numeric control flag, index, or state parameter `dw_flags` (`uint32_t`).
 * @param ph_reg_data Output pointer `ph_reg_data` receiving the requested interface or context pointer.
 * @param f_remove_items Numeric control flag, index, or state parameter `f_remove_items` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiAdvertiseScriptW(const uint16_t* sz_script_file, uint32_t dw_flags, void** ph_reg_data, int32_t f_remove_items);

/**
 * @brief Applies one or more patches to products that are eligible to receive the patch.
 * @param szPatchPackages Null-terminated ANSI string parameter `szPatchPackages`.
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szPropertiesList Null-terminated ANSI string parameter `szPropertiesList`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiApplyMultiplePatchesA(const char* szPatchPackages, const char* szProductCode, const char* szPropertiesList);

/**
 * @brief Applies one or more patches to products that are eligible to receive the patch.
 * @param szPatchPackages Null-terminated UTF-16LE string parameter `szPatchPackages`.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szPropertiesList Null-terminated UTF-16LE string parameter `szPropertiesList`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiApplyMultiplePatchesW(const uint16_t* szPatchPackages, const uint16_t* szProductCode, const uint16_t* szPropertiesList);

/**
 * @brief Applies a patch using an ANSI patch package path.
 * @param sz_patch_package Null-terminated ANSI string parameter `sz_patch_package`.
 * @param sz_install_package Null-terminated ANSI string parameter `sz_install_package`.
 * @param e_install_type Numeric control flag, index, or state parameter `e_install_type` (`int32_t`).
 * @param sz_command_line Null-terminated ANSI string parameter `sz_command_line`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiApplyPatchA(const char* sz_patch_package, const char* sz_install_package, int32_t e_install_type, const char* sz_command_line);

/**
 * @brief Applies a patch using a Unicode patch package path.
 * @param sz_patch_package Null-terminated UTF-16LE string parameter `sz_patch_package`.
 * @param sz_install_package Null-terminated UTF-16LE string parameter `sz_install_package`.
 * @param e_install_type Numeric control flag, index, or state parameter `e_install_type` (`int32_t`).
 * @param sz_command_line Null-terminated UTF-16LE string parameter `sz_command_line`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiApplyPatchW(const uint16_t* sz_patch_package, const uint16_t* sz_install_package, int32_t e_install_type, const uint16_t* sz_command_line);

/**
 * @brief Begins a transaction (ANSI).
 * @param szName Null-terminated ANSI string parameter `szName`.
 * @param dwTransactionAttributes Numeric control flag, index, or state parameter `dwTransactionAttributes` (`uint32_t`).
 * @param phTransactionHandle Output pointer receiving the allocated or resolved `phTransactionHandle` Windows Installer handle.
 * @param phChangeOfOwnerEvent Output pointer `phChangeOfOwnerEvent` receiving the requested interface or context pointer.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiBeginTransactionA(const char* szName, uint32_t dwTransactionAttributes, MSIHANDLE* phTransactionHandle, void** phChangeOfOwnerEvent);

/**
 * @brief Begins a transaction (Unicode).
 * @param szName Null-terminated UTF-16LE string parameter `szName`.
 * @param dwTransactionAttributes Numeric control flag, index, or state parameter `dwTransactionAttributes` (`uint32_t`).
 * @param phTransactionHandle Output pointer receiving the allocated or resolved `phTransactionHandle` Windows Installer handle.
 * @param phChangeOfOwnerEvent Output pointer `phChangeOfOwnerEvent` receiving the requested interface or context pointer.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiBeginTransactionW(const uint16_t* szName, uint32_t dwTransactionAttributes, MSIHANDLE* phTransactionHandle, void** phChangeOfOwnerEvent);

/**
 * @brief Closes all open installation handles for the current process.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCloseAllHandles(void);

/**
 * @brief Closes an open installation handle.
 * @param handle Windows Installer handle `handle` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCloseHandle(MSIHANDLE handle);

/**
 * @brief Obtains user information for a product (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCollectUserInfoA(const char* szProduct);

/**
 * @brief Obtains user information for a product (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCollectUserInfoW(const uint16_t* szProduct);

/**
 * @brief Configures the installed state for a product feature (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureFeatureA(const char* szProduct, const char* szFeature, int32_t eInstallState);

/**
 * @brief Configures a feature from a descriptor (ANSI). This is an unimplemented stub.
 * @param szDescriptor Null-terminated ANSI string parameter `szDescriptor`.
 * @param eInstallLevel Numeric control flag, index, or state parameter `eInstallLevel` (`int32_t`).
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureFeatureFromDescriptorA(const char* szDescriptor, int32_t eInstallLevel, int32_t eInstallState);

/**
 * @brief Configures a feature from a descriptor (Unicode). This is an unimplemented stub.
 * @param szDescriptor Null-terminated UTF-16LE string parameter `szDescriptor`.
 * @param eInstallLevel Numeric control flag, index, or state parameter `eInstallLevel` (`int32_t`).
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureFeatureFromDescriptorW(const uint16_t* szDescriptor, int32_t eInstallLevel, int32_t eInstallState);

/**
 * @brief Configures the installed state for a product feature (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureFeatureW(const uint16_t* szProduct, const uint16_t* szFeature, int32_t eInstallState);

/**
 * @brief Installs or configures a product.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param i_install_level Numeric control flag, index, or state parameter `i_install_level` (`int32_t`).
 * @param e_install_state Numeric control flag, index, or state parameter `e_install_state` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureProductA(const char* sz_product, int32_t i_install_level, int32_t e_install_state);

/**
 * @brief Installs or uninstalls a product with advanced options (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param iInstallLevel Numeric control flag, index, or state parameter `iInstallLevel` (`int32_t`).
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @param szCommandLine Null-terminated ANSI string parameter `szCommandLine`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureProductExA(const char* szProduct, int32_t iInstallLevel, int32_t eInstallState, const char* szCommandLine);

/**
 * @brief Installs or uninstalls a product with advanced options (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param iInstallLevel Numeric control flag, index, or state parameter `iInstallLevel` (`int32_t`).
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @param szCommandLine Null-terminated UTF-16LE string parameter `szCommandLine`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureProductExW(const uint16_t* szProduct, int32_t iInstallLevel, int32_t eInstallState, const uint16_t* szCommandLine);

/**
 * @brief Installs or configures a product.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param i_install_level Numeric control flag, index, or state parameter `i_install_level` (`int32_t`).
 * @param e_install_state Numeric control flag, index, or state parameter `e_install_state` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiConfigureProductW(const uint16_t* sz_product, int32_t i_install_level, int32_t e_install_state);

/**
 * @brief Creates the installer cache directory and secures it.
 * @param dwArchitecture Numeric control flag, index, or state parameter `dwArchitecture` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCreateAndVerifyInstallerDirectory(uint32_t dwArchitecture);

/**
 * @brief Creates a new record object with the specified number of fields.
 * @param cParams Numeric control flag, index, or state parameter `cParams` (`uint32_t`).
 * @return Allocated `MSIHANDLE`, or `0` (`MSI_NULL_HANDLE`) on failure.
 */
MSIHANDLE MSI_WINAPI MsiCreateRecord(uint32_t cParams);

/**
 * @brief Creates summary information for a transform file (ANSI).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param hDatabaseReference Windows Installer handle `hDatabaseReference` referencing the target session, database, view, or record.
 * @param szTransformFile Null-terminated ANSI string parameter `szTransformFile`.
 * @param iErrorConditions Numeric control flag, index, or state parameter `iErrorConditions` (`int32_t`).
 * @param iValidation Numeric control flag, index, or state parameter `iValidation` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCreateTransformSummaryInfoA(MSIHANDLE hDatabase, MSIHANDLE hDatabaseReference, const char* szTransformFile, int32_t iErrorConditions, int32_t iValidation);

/**
 * @brief Creates summary information for a transform file.
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param hDatabaseReference Windows Installer handle `hDatabaseReference` referencing the target session, database, view, or record.
 * @param szTransformFile Null-terminated UTF-16LE string parameter `szTransformFile`.
 * @param iErrorConditions Numeric control flag, index, or state parameter `iErrorConditions` (`int32_t`).
 * @param iValidation Numeric control flag, index, or state parameter `iValidation` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiCreateTransformSummaryInfoW(MSIHANDLE hDatabase, MSIHANDLE hDatabaseReference, const uint16_t* szTransformFile, int32_t iErrorConditions, int32_t iValidation);

/**
 * @brief Applies a transform to a database.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_transform_file Null-terminated ANSI string parameter `sz_transform_file`.
 * @param i_error_conditions Numeric control flag, index, or state parameter `i_error_conditions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseApplyTransformA(MSIHANDLE h_database, const char* sz_transform_file, uint32_t i_error_conditions);

/**
 * @brief Applies a transform to a database.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_transform_file Null-terminated UTF-16LE string parameter `sz_transform_file`.
 * @param i_error_conditions Numeric control flag, index, or state parameter `i_error_conditions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseApplyTransformW(MSIHANDLE h_database, const uint16_t* sz_transform_file, uint32_t i_error_conditions);

/**
 * @brief Commits changes made to a database to the backing `.msi` file on disk.
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseCommit(MSIHANDLE hDatabase);

/**
 * @brief Exports an Installer table to an IDT file.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_table_name Null-terminated ANSI string parameter `sz_table_name`.
 * @param sz_folder_path Null-terminated ANSI string parameter `sz_folder_path`.
 * @param sz_file_name Null-terminated ANSI string parameter `sz_file_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseExportA(MSIHANDLE h_database, const char* sz_table_name, const char* sz_folder_path, const char* sz_file_name);

/**
 * @brief Exports an Installer table to an IDT file.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_table_name Null-terminated UTF-16LE string parameter `sz_table_name`.
 * @param sz_folder_path Null-terminated UTF-16LE string parameter `sz_folder_path`.
 * @param sz_file_name Null-terminated UTF-16LE string parameter `sz_file_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseExportW(MSIHANDLE h_database, const uint16_t* sz_table_name, const uint16_t* sz_folder_path, const uint16_t* sz_file_name);

/**
 * @brief Generates a transform between two databases (ANSI).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param hDatabaseReference Windows Installer handle `hDatabaseReference` referencing the target session, database, view, or record.
 * @param szTransformFile Null-terminated ANSI string parameter `szTransformFile`.
 * @param iErrorConditions Numeric control flag, index, or state parameter `iErrorConditions` (`int32_t`).
 * @param iValidation Numeric control flag, index, or state parameter `iValidation` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseGenerateTransformA(MSIHANDLE hDatabase, MSIHANDLE hDatabaseReference, const char* szTransformFile, int32_t iErrorConditions, int32_t iValidation);

/**
 * @brief Generates a transform between two databases.
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param hDatabaseReference Windows Installer handle `hDatabaseReference` referencing the target session, database, view, or record.
 * @param szTransformFile Null-terminated UTF-16LE string parameter `szTransformFile`.
 * @param iErrorConditions Numeric control flag, index, or state parameter `iErrorConditions` (`int32_t`).
 * @param iValidation Numeric control flag, index, or state parameter `iValidation` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseGenerateTransformW(MSIHANDLE hDatabase, MSIHANDLE hDatabaseReference, const uint16_t* szTransformFile, int32_t iErrorConditions, int32_t iValidation);

/**
 * @brief Gets a record containing the names of all primary key columns for a specified table (ANSI).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szTableName Null-terminated ANSI string parameter `szTableName`.
 * @param phRecord Output pointer receiving the allocated or resolved `phRecord` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseGetPrimaryKeysA(MSIHANDLE hDatabase, const char* szTableName, MSIHANDLE* phRecord);

/**
 * @brief Gets a record containing the names of all primary key columns for a specified table (Unicode).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szTableName Null-terminated UTF-16LE string parameter `szTableName`.
 * @param phRecord Output pointer receiving the allocated or resolved `phRecord` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseGetPrimaryKeysW(MSIHANDLE hDatabase, const uint16_t* szTableName, MSIHANDLE* phRecord);

/**
 * @brief Imports an Installer Database Text (IDT) file into a database (ANSI).
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_folder_path Null-terminated ANSI string parameter `sz_folder_path`.
 * @param sz_file_name Null-terminated ANSI string parameter `sz_file_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseImportA(MSIHANDLE h_database, const char* sz_folder_path, const char* sz_file_name);

/**
 * @brief Imports an Installer Database Text (IDT) file into a database (Unicode).
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param sz_folder_path Null-terminated UTF-16LE string parameter `sz_folder_path`.
 * @param sz_file_name Null-terminated UTF-16LE string parameter `sz_file_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseImportW(MSIHANDLE h_database, const uint16_t* sz_folder_path, const uint16_t* sz_file_name);

/**
 * @brief Returns the persistent state of a table in ANSI (`A`).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szTableName Null-terminated ANSI string parameter `szTableName`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiDatabaseIsTablePersistentA(MSIHANDLE hDatabase, const char* szTableName);

/**
 * @brief Returns the persistent state of a table in Unicode (`W`).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szTableName Null-terminated UTF-16LE string parameter `szTableName`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiDatabaseIsTablePersistentW(MSIHANDLE hDatabase, const uint16_t* szTableName);

/**
 * @brief Merges two databases together.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param h_database_merge Windows Installer handle `h_database_merge` referencing the target session, database, view, or record.
 * @param sz_table_name Null-terminated ANSI string parameter `sz_table_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseMergeA(MSIHANDLE h_database, MSIHANDLE h_database_merge, const char* sz_table_name);

/**
 * @brief Merges two databases together.
 * @param h_database Windows Installer handle `h_database` referencing the target session, database, view, or record.
 * @param h_database_merge Windows Installer handle `h_database_merge` referencing the target session, database, view, or record.
 * @param sz_table_name Null-terminated UTF-16LE string parameter `sz_table_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseMergeW(MSIHANDLE h_database, MSIHANDLE h_database_merge, const uint16_t* sz_table_name);

/**
 * @brief Prepares a database query and creates a view object in ANSI (`A`).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szQuery Null-terminated ANSI string parameter `szQuery`.
 * @param phView Output pointer receiving the allocated or resolved `phView` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseOpenViewA(MSIHANDLE hDatabase, const char* szQuery, MSIHANDLE* phView);

/**
 * @brief Prepares a database query and creates a view object in Unicode (`W`).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szQuery Null-terminated UTF-16LE string parameter `szQuery`.
 * @param phView Output pointer receiving the allocated or resolved `phView` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDatabaseOpenViewW(MSIHANDLE hDatabase, const uint16_t* szQuery, MSIHANDLE* phView);

/**
 * @brief Parse MSI component descriptor (ANSI).
 * @param szDescriptor Null-terminated ANSI string parameter `szDescriptor`.
 * @param szProductCode Caller-allocated ANSI output buffer `szProductCode` (or NULL when querying length).
 * @param szFeatureId Caller-allocated ANSI output buffer `szFeatureId` (or NULL when querying length).
 * @param szComponentCode Caller-allocated ANSI output buffer `szComponentCode` (or NULL when querying length).
 * @param pdwArgsOffset In/out or output pointer `pdwArgsOffset` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDecomposeDescriptorA(const char* szDescriptor, char* szProductCode, char* szFeatureId, char* szComponentCode, uint32_t* pdwArgsOffset);

/**
 * @brief Parse MSI component descriptor (Unicode).
 * @param szDescriptor Null-terminated UTF-16LE string parameter `szDescriptor`.
 * @param szProductCode Caller-allocated UTF-16LE output buffer `szProductCode` (or NULL when querying length).
 * @param szFeatureId Caller-allocated UTF-16LE output buffer `szFeatureId` (or NULL when querying length).
 * @param szComponentCode Caller-allocated UTF-16LE output buffer `szComponentCode` (or NULL when querying length).
 * @param pdwArgsOffset In/out or output pointer `pdwArgsOffset` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDecomposeDescriptorW(const uint16_t* szDescriptor, uint16_t* szProductCode, uint16_t* szFeatureId, uint16_t* szComponentCode, uint32_t* pdwArgsOffset);

/**
 * @brief Deletes user data (ANSI). This is an unimplemented stub.
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserName Null-terminated ANSI string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDeleteUserDataA(const char* szProductCode, const char* szUserName, uint32_t dwReserved);

/**
 * @brief Deletes user data (Unicode). This is an unimplemented stub.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserName Null-terminated UTF-16LE string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDeleteUserDataW(const uint16_t* szProductCode, const uint16_t* szUserName, uint32_t dwReserved);

/**
 * @brief Determines whether a set of patches apply to a product.
 * @param szProductPackagePath Null-terminated ANSI string parameter `szProductPackagePath`.
 * @param cPatchInfo Numeric control flag, index, or state parameter `cPatchInfo` (`uint32_t`).
 * @param pPatchInfo Opaque window, automation, callback context, or transaction pointer `pPatchInfo`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDetermineApplicablePatchesA(const char* szProductPackagePath, uint32_t cPatchInfo, void* pPatchInfo);

/**
 * @brief Determines whether a set of patches apply to a product.
 * @param szProductPackagePath Null-terminated UTF-16LE string parameter `szProductPackagePath`.
 * @param cPatchInfo Numeric control flag, index, or state parameter `cPatchInfo` (`uint32_t`).
 * @param pPatchInfo Opaque window, automation, callback context, or transaction pointer `pPatchInfo`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDetermineApplicablePatchesW(const uint16_t* szProductPackagePath, uint32_t cPatchInfo, void* pPatchInfo);

/**
 * @brief Determines the sequence of patches using ANSI strings.
 * @param sz_product_code Null-terminated ANSI string parameter `sz_product_code`.
 * @param sz_user_sid Null-terminated ANSI string parameter `sz_user_sid`.
 * @param u_context Numeric control flag, index, or state parameter `u_context` (`int32_t`).
 * @param c_patch_info Numeric control flag, index, or state parameter `c_patch_info` (`uint32_t`).
 * @param p_patch_info Opaque window, automation, callback context, or transaction pointer `p_patch_info`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDeterminePatchSequenceA(const char* sz_product_code, const char* sz_user_sid, int32_t u_context, uint32_t c_patch_info, void* p_patch_info);

/**
 * @brief Determines the sequence of patches using Unicode strings.
 * @param sz_product_code Null-terminated UTF-16LE string parameter `sz_product_code`.
 * @param sz_user_sid Null-terminated UTF-16LE string parameter `sz_user_sid`.
 * @param u_context Numeric control flag, index, or state parameter `u_context` (`int32_t`).
 * @param c_patch_info Numeric control flag, index, or state parameter `c_patch_info` (`uint32_t`).
 * @param p_patch_info Opaque window, automation, callback context, or transaction pointer `p_patch_info`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDeterminePatchSequenceW(const uint16_t* sz_product_code, const uint16_t* sz_user_sid, int32_t u_context, uint32_t c_patch_info, void* p_patch_info);

/**
 * @brief Executes a built-in action, custom action, or user interface wizard sequence (ANSI).
 * @param h_install Windows Installer handle `h_install` referencing the target session, database, view, or record.
 * @param sz_action Null-terminated ANSI string parameter `sz_action`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDoActionA(MSIHANDLE h_install, const char* sz_action);

/**
 * @brief Executes a built-in action, custom action, or user interface wizard sequence (Unicode).
 * @param h_install Windows Installer handle `h_install` referencing the target session, database, view, or record.
 * @param sz_action Null-terminated UTF-16LE string parameter `sz_action`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiDoActionW(MSIHANDLE h_install, const uint16_t* sz_action);

/**
 * @brief Enables logging to a specified file using ANSI strings.
 * @param dw_log_mode Numeric control flag, index, or state parameter `dw_log_mode` (`uint32_t`).
 * @param sz_log_file Null-terminated ANSI string parameter `sz_log_file`.
 * @param dw_log_attributes Numeric control flag, index, or state parameter `dw_log_attributes` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnableLogA(uint32_t dw_log_mode, const char* sz_log_file, uint32_t dw_log_attributes);

/**
 * @brief Enables logging to a specified file using Unicode strings.
 * @param dw_log_mode Numeric control flag, index, or state parameter `dw_log_mode` (`uint32_t`).
 * @param sz_log_file Null-terminated UTF-16LE string parameter `sz_log_file`.
 * @param dw_log_attributes Numeric control flag, index, or state parameter `dw_log_attributes` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnableLogW(uint32_t dw_log_mode, const uint16_t* sz_log_file, uint32_t dw_log_attributes);

/**
 * @brief Enables UI preview mode for the installer.
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param phPreview Output pointer receiving the allocated or resolved `phPreview` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnableUIPreview(MSIHANDLE hDatabase, MSIHANDLE* phPreview);

/**
 * @brief Enables UI preview mode for the specified installation handle.
 * @param h_install Windows Installer handle `h_install` referencing the target session, database, view, or record.
 * @param ph_preview Output pointer `ph_preview` receiving the requested interface or context pointer.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnableUIPreview_(MSIHANDLE h_install, void** ph_preview);

/**
 * @brief Ends a transaction.
 * @param dwTransactionState Numeric control flag, index, or state parameter `dwTransactionState` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEndTransaction(uint32_t dwTransactionState);

/**
 * @brief Enumerates the clients for a given component (ANSI).
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated ANSI output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumClientsA(const char* szComponent, uint32_t iProductIndex, char* lpProductBuf);

/**
 * @brief Enumerates the clients for a given component with advanced options (ANSI).
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwProductIndex Numeric control flag, index, or state parameter `dwProductIndex` (`uint32_t`).
 * @param szProductBuf Caller-allocated ANSI output buffer `szProductBuf` (or NULL when querying length).
 * @param pdwContext In/out or output pointer `pdwContext` of type `uint32_t*`.
 * @param szSidBuf Caller-allocated ANSI output buffer `szSidBuf` (or NULL when querying length).
 * @param pcchSidBuf In/out or output pointer `pcchSidBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumClientsExA(const char* szComponent, const char* szUserSid, uint32_t dwContext, uint32_t dwProductIndex, char* szProductBuf, uint32_t* pdwContext, char* szSidBuf, uint32_t* pcchSidBuf);

/**
 * @brief Enumerates the clients for a given component with advanced options (Unicode).
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwProductIndex Numeric control flag, index, or state parameter `dwProductIndex` (`uint32_t`).
 * @param szProductBuf Caller-allocated UTF-16LE output buffer `szProductBuf` (or NULL when querying length).
 * @param pdwContext In/out or output pointer `pdwContext` of type `uint32_t*`.
 * @param szSidBuf Caller-allocated UTF-16LE output buffer `szSidBuf` (or NULL when querying length).
 * @param pcchSidBuf In/out or output pointer `pcchSidBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumClientsExW(const uint16_t* szComponent, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwProductIndex, uint16_t* szProductBuf, uint32_t* pdwContext, uint16_t* szSidBuf, uint32_t* pcchSidBuf);

/**
 * @brief Enumerates the clients for a given component (Unicode).
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated UTF-16LE output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumClientsW(const uint16_t* szComponent, uint32_t iProductIndex, uint16_t* lpProductBuf);

/**
 * @brief Enumerate drive costs for component (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @param szDriveBuf Caller-allocated ANSI output buffer `szDriveBuf` (or NULL when querying length).
 * @param pcchDriveBuf In/out or output pointer `pcchDriveBuf` of type `uint32_t*`.
 * @param piCost In/out or output pointer `piCost` of type `int32_t*`.
 * @param piTempCost In/out or output pointer `piTempCost` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentCostsA(MSIHANDLE hInstall, const char* szComponent, uint32_t dwIndex, int32_t iState, char* szDriveBuf, uint32_t* pcchDriveBuf, int32_t* piCost, int32_t* piTempCost);

/**
 * @brief Enumerate drive costs for component (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @param szDriveBuf Caller-allocated UTF-16LE output buffer `szDriveBuf` (or NULL when querying length).
 * @param pcchDriveBuf In/out or output pointer `pcchDriveBuf` of type `uint32_t*`.
 * @param piCost In/out or output pointer `piCost` of type `int32_t*`.
 * @param piTempCost In/out or output pointer `piTempCost` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentCostsW(MSIHANDLE hInstall, const uint16_t* szComponent, uint32_t dwIndex, int32_t iState, uint16_t* szDriveBuf, uint32_t* pcchDriveBuf, int32_t* piCost, int32_t* piTempCost);

/**
 * @brief Enumerates the qualifiers for a given component (ANSI).
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param iIndex Numeric control flag, index, or state parameter `iIndex` (`uint32_t`).
 * @param lpQualifierBuf Caller-allocated ANSI output buffer `lpQualifierBuf` (or NULL when querying length).
 * @param pcchQualifierBuf In/out or output pointer `pcchQualifierBuf` of type `uint32_t*`.
 * @param lpApplicationDataBuf Caller-allocated ANSI output buffer `lpApplicationDataBuf` (or NULL when querying length).
 * @param pcchApplicationDataBuf In/out or output pointer `pcchApplicationDataBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentQualifiersA(const char* szComponent, uint32_t iIndex, char* lpQualifierBuf, uint32_t* pcchQualifierBuf, char* lpApplicationDataBuf, uint32_t* pcchApplicationDataBuf);

/**
 * @brief Enumerates the qualifiers for a given component (Unicode).
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param iIndex Numeric control flag, index, or state parameter `iIndex` (`uint32_t`).
 * @param lpQualifierBuf Caller-allocated UTF-16LE output buffer `lpQualifierBuf` (or NULL when querying length).
 * @param pcchQualifierBuf In/out or output pointer `pcchQualifierBuf` of type `uint32_t*`.
 * @param lpApplicationDataBuf Caller-allocated UTF-16LE output buffer `lpApplicationDataBuf` (or NULL when querying length).
 * @param pcchApplicationDataBuf In/out or output pointer `pcchApplicationDataBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentQualifiersW(const uint16_t* szComponent, uint32_t iIndex, uint16_t* lpQualifierBuf, uint32_t* pcchQualifierBuf, uint16_t* lpApplicationDataBuf, uint32_t* pcchApplicationDataBuf);

/**
 * @brief Enumerates the installed components (ANSI).
 * @param iComponentIndex Numeric control flag, index, or state parameter `iComponentIndex` (`uint32_t`).
 * @param lpComponentBuf Caller-allocated ANSI output buffer `lpComponentBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentsA(uint32_t iComponentIndex, char* lpComponentBuf);

/**
 * @brief Enumerates the components with advanced options (ANSI).
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szInstalledComponentCode Caller-allocated ANSI output buffer `szInstalledComponentCode` (or NULL when querying length).
 * @param pdwInstalledContext In/out or output pointer `pdwInstalledContext` of type `uint32_t*`.
 * @param szSid Caller-allocated ANSI output buffer `szSid` (or NULL when querying length).
 * @param pcchSid In/out or output pointer `pcchSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentsExA(const char* szUserSid, uint32_t dwContext, uint32_t dwIndex, char* szInstalledComponentCode, uint32_t* pdwInstalledContext, char* szSid, uint32_t* pcchSid);

/**
 * @brief Enumerates the components with advanced options (Unicode).
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szInstalledComponentCode Caller-allocated UTF-16LE output buffer `szInstalledComponentCode` (or NULL when querying length).
 * @param pdwInstalledContext In/out or output pointer `pdwInstalledContext` of type `uint32_t*`.
 * @param szSid Caller-allocated UTF-16LE output buffer `szSid` (or NULL when querying length).
 * @param pcchSid In/out or output pointer `pcchSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentsExW(const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwIndex, uint16_t* szInstalledComponentCode, uint32_t* pdwInstalledContext, uint16_t* szSid, uint32_t* pcchSid);

/**
 * @brief Enumerates the installed components (Unicode).
 * @param iComponentIndex Numeric control flag, index, or state parameter `iComponentIndex` (`uint32_t`).
 * @param lpComponentBuf Caller-allocated UTF-16LE output buffer `lpComponentBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumComponentsW(uint32_t iComponentIndex, uint16_t* lpComponentBuf);

/**
 * @brief Enumerates the published features for a given product (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param iFeatureIndex Numeric control flag, index, or state parameter `iFeatureIndex` (`uint32_t`).
 * @param lpFeatureBuf Caller-allocated ANSI output buffer `lpFeatureBuf` (or NULL when querying length).
 * @param lpParentBuf Caller-allocated ANSI output buffer `lpParentBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumFeaturesA(const char* szProduct, uint32_t iFeatureIndex, char* lpFeatureBuf, char* lpParentBuf);

/**
 * @brief Enumerates the published features for a given product (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param iFeatureIndex Numeric control flag, index, or state parameter `iFeatureIndex` (`uint32_t`).
 * @param lpFeatureBuf Caller-allocated UTF-16LE output buffer `lpFeatureBuf` (or NULL when querying length).
 * @param lpParentBuf Caller-allocated UTF-16LE output buffer `lpParentBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumFeaturesW(const uint16_t* szProduct, uint32_t iFeatureIndex, uint16_t* lpFeatureBuf, uint16_t* lpParentBuf);

/**
 * @brief Enumerates the patches for a given product (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param iPatchIndex Numeric control flag, index, or state parameter `iPatchIndex` (`uint32_t`).
 * @param lpPatchBuf Caller-allocated ANSI output buffer `lpPatchBuf` (or NULL when querying length).
 * @param lpTransformsBuf Caller-allocated ANSI output buffer `lpTransformsBuf` (or NULL when querying length).
 * @param pcchTransformsBuf In/out or output pointer `pcchTransformsBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumPatchesA(const char* szProduct, uint32_t iPatchIndex, char* lpPatchBuf, char* lpTransformsBuf, uint32_t* pcchTransformsBuf);

/**
 * @brief Enumerates the patches with advanced options (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwFilter Numeric control flag, index, or state parameter `dwFilter` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szPatchCode Caller-allocated ANSI output buffer `szPatchCode` (or NULL when querying length).
 * @param szTargetProductCode Caller-allocated ANSI output buffer `szTargetProductCode` (or NULL when querying length).
 * @param pdwTargetProductContext In/out or output pointer `pdwTargetProductContext` of type `uint32_t*`.
 * @param szTargetUserSid Caller-allocated ANSI output buffer `szTargetUserSid` (or NULL when querying length).
 * @param pcchTargetUserSid In/out or output pointer `pcchTargetUserSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumPatchesExA(const char* szProductCode, const char* szUserSid, uint32_t dwContext, uint32_t dwFilter, uint32_t dwIndex, char* szPatchCode, char* szTargetProductCode, uint32_t* pdwTargetProductContext, char* szTargetUserSid, uint32_t* pcchTargetUserSid);

/**
 * @brief Enumerates the patches with advanced options (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwFilter Numeric control flag, index, or state parameter `dwFilter` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szPatchCode Caller-allocated UTF-16LE output buffer `szPatchCode` (or NULL when querying length).
 * @param szTargetProductCode Caller-allocated UTF-16LE output buffer `szTargetProductCode` (or NULL when querying length).
 * @param pdwTargetProductContext In/out or output pointer `pdwTargetProductContext` of type `uint32_t*`.
 * @param szTargetUserSid Caller-allocated UTF-16LE output buffer `szTargetUserSid` (or NULL when querying length).
 * @param pcchTargetUserSid In/out or output pointer `pcchTargetUserSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumPatchesExW(const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwFilter, uint32_t dwIndex, uint16_t* szPatchCode, uint16_t* szTargetProductCode, uint32_t* pdwTargetProductContext, uint16_t* szTargetUserSid, uint32_t* pcchTargetUserSid);

/**
 * @brief Enumerates the patches for a given product (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param iPatchIndex Numeric control flag, index, or state parameter `iPatchIndex` (`uint32_t`).
 * @param lpPatchBuf Caller-allocated UTF-16LE output buffer `lpPatchBuf` (or NULL when querying length).
 * @param lpTransformsBuf Caller-allocated UTF-16LE output buffer `lpTransformsBuf` (or NULL when querying length).
 * @param pcchTransformsBuf In/out or output pointer `pcchTransformsBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumPatchesW(const uint16_t* szProduct, uint32_t iPatchIndex, uint16_t* lpPatchBuf, uint16_t* lpTransformsBuf, uint32_t* pcchTransformsBuf);

/**
 * @brief Enumerates through all the products currently advertised or installed (ANSI).
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated ANSI output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumProductsA(uint32_t iProductIndex, char* lpProductBuf);

/**
 * @brief Enumerates the products with advanced options (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szInstalledProductCode Caller-allocated ANSI output buffer `szInstalledProductCode` (or NULL when querying length).
 * @param pdwInstalledContext In/out or output pointer `pdwInstalledContext` of type `uint32_t*`.
 * @param szSid Caller-allocated ANSI output buffer `szSid` (or NULL when querying length).
 * @param pcchSid In/out or output pointer `pcchSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumProductsExA(const char* szProductCode, const char* szUserSid, uint32_t dwContext, uint32_t dwIndex, char* szInstalledProductCode, uint32_t* pdwInstalledContext, char* szSid, uint32_t* pcchSid);

/**
 * @brief Enumerates the products with advanced options (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szInstalledProductCode Caller-allocated UTF-16LE output buffer `szInstalledProductCode` (or NULL when querying length).
 * @param pdwInstalledContext In/out or output pointer `pdwInstalledContext` of type `uint32_t*`.
 * @param szSid Caller-allocated UTF-16LE output buffer `szSid` (or NULL when querying length).
 * @param pcchSid In/out or output pointer `pcchSid` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumProductsExW(const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwIndex, uint16_t* szInstalledProductCode, uint32_t* pdwInstalledContext, uint16_t* szSid, uint32_t* pcchSid);

/**
 * @brief Enumerates through all the products currently advertised or installed (Unicode).
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated UTF-16LE output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumProductsW(uint32_t iProductIndex, uint16_t* lpProductBuf);

/**
 * @brief Enumerates the related products (ANSI).
 * @param szUpgradeCode Null-terminated ANSI string parameter `szUpgradeCode`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated ANSI output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumRelatedProductsA(const char* szUpgradeCode, uint32_t dwReserved, uint32_t iProductIndex, char* lpProductBuf);

/**
 * @brief Enumerates the related products (Unicode).
 * @param szUpgradeCode Null-terminated UTF-16LE string parameter `szUpgradeCode`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @param iProductIndex Numeric control flag, index, or state parameter `iProductIndex` (`uint32_t`).
 * @param lpProductBuf Caller-allocated UTF-16LE output buffer `lpProductBuf` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiEnumRelatedProductsW(const uint16_t* szUpgradeCode, uint32_t dwReserved, uint32_t iProductIndex, uint16_t* lpProductBuf);

/**
 * @brief Evaluates a conditional expression using session properties (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szCondition Null-terminated ANSI string parameter `szCondition`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiEvaluateConditionA(MSIHANDLE hInstall, const char* szCondition);

/**
 * @brief Evaluates a conditional expression using session properties (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szCondition Null-terminated UTF-16LE string parameter `szCondition`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiEvaluateConditionW(MSIHANDLE hInstall, const uint16_t* szCondition);

/**
 * @brief Extracts patch XML data using ANSI strings.
 * @param sz_patch_path Null-terminated ANSI string parameter `sz_patch_path`.
 * @param dw_flags Numeric control flag, index, or state parameter `dw_flags` (`uint32_t`).
 * @param sz_xml_data Caller-allocated ANSI output buffer `sz_xml_data` (or NULL when querying length).
 * @param pcch_xml_data In/out or output pointer `pcch_xml_data` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiExtractPatchXMLDataA(const char* sz_patch_path, uint32_t dw_flags, char* sz_xml_data, uint32_t* pcch_xml_data);

/**
 * @brief Extracts patch XML data using Unicode strings.
 * @param sz_patch_path Null-terminated UTF-16LE string parameter `sz_patch_path`.
 * @param dw_flags Numeric control flag, index, or state parameter `dw_flags` (`uint32_t`).
 * @param sz_xml_data Caller-allocated UTF-16LE output buffer `sz_xml_data` (or NULL when querying length).
 * @param pcch_xml_data In/out or output pointer `pcch_xml_data` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiExtractPatchXMLDataW(const uint16_t* sz_patch_path, uint32_t dw_flags, uint16_t* sz_xml_data, uint32_t* pcch_xml_data);

/**
 * @brief Formats a record using a format string and session properties (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param szResultBuf Caller-allocated ANSI output buffer `szResultBuf` (or NULL when querying length).
 * @param pcchResultBuf In/out or output pointer `pcchResultBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiFormatRecordA(MSIHANDLE hInstall, MSIHANDLE hRecord, char* szResultBuf, uint32_t* pcchResultBuf);

/**
 * @brief Formats a record using a format string and session properties (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param szResultBuf Caller-allocated UTF-16LE output buffer `szResultBuf` (or NULL when querying length).
 * @param pcchResultBuf In/out or output pointer `pcchResultBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiFormatRecordW(MSIHANDLE hInstall, MSIHANDLE hRecord, uint16_t* szResultBuf, uint32_t* pcchResultBuf);

/**
 * @brief Retrieves a handle to the active database for the installation.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @return Allocated `MSIHANDLE`, or `0` (`MSI_NULL_HANDLE`) on failure.
 */
MSIHANDLE MSI_WINAPI MsiGetActiveDatabase(MSIHANDLE hInstall);

/**
 * @brief Locate component file path for the current user (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param lpPathBuf Caller-allocated ANSI output buffer `lpPathBuf` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetComponentPathA(const char* szProduct, const char* szComponent, char* lpPathBuf, uint32_t* pcchBuf);

/**
 * @brief Locate component file path (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szComponentCode Null-terminated ANSI string parameter `szComponentCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param lpOutPathBuffer Caller-allocated ANSI output buffer `lpOutPathBuffer` (or NULL when querying length).
 * @param pcchOutPathBuffer In/out or output pointer `pcchOutPathBuffer` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetComponentPathExA(const char* szProductCode, const char* szComponentCode, const char* szUserSid, uint32_t dwContext, char* lpOutPathBuffer, uint32_t* pcchOutPathBuffer);

/**
 * @brief Locate component file path (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szComponentCode Null-terminated UTF-16LE string parameter `szComponentCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param lpOutPathBuffer Caller-allocated UTF-16LE output buffer `lpOutPathBuffer` (or NULL when querying length).
 * @param pcchOutPathBuffer In/out or output pointer `pcchOutPathBuffer` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetComponentPathExW(const uint16_t* szProductCode, const uint16_t* szComponentCode, const uint16_t* szUserSid, uint32_t dwContext, uint16_t* lpOutPathBuffer, uint32_t* pcchOutPathBuffer);

/**
 * @brief Locate component file path for the current user (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param lpPathBuf Caller-allocated UTF-16LE output buffer `lpPathBuf` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetComponentPathW(const uint16_t* szProduct, const uint16_t* szComponent, uint16_t* lpPathBuf, uint32_t* pcchBuf);

/**
 * @brief Get current and action state for component (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param piInstalled In/out or output pointer `piInstalled` of type `int32_t*`.
 * @param piAction In/out or output pointer `piAction` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetComponentStateA(MSIHANDLE hInstall, const char* szComponent, int32_t* piInstalled, int32_t* piAction);

/**
 * @brief Get current and action state for component (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param piInstalled In/out or output pointer `piInstalled` of type `int32_t*`.
 * @param piAction In/out or output pointer `piAction` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetComponentStateW(MSIHANDLE hInstall, const uint16_t* szComponent, int32_t* piInstalled, int32_t* piAction);

/**
 * @brief Returns the state of the database.
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetDatabaseState(MSIHANDLE hDatabase);

/**
 * @brief Calculate feature disk cost (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param iCostTree Numeric control flag, index, or state parameter `iCostTree` (`int32_t`).
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @param piCost In/out or output pointer `piCost` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureCostA(MSIHANDLE hInstall, const char* szFeature, int32_t iCostTree, int32_t iState, int32_t* piCost);

/**
 * @brief Calculate feature disk cost (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param iCostTree Numeric control flag, index, or state parameter `iCostTree` (`int32_t`).
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @param piCost In/out or output pointer `piCost` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureCostW(MSIHANDLE hInstall, const uint16_t* szFeature, int32_t iCostTree, int32_t iState, int32_t* piCost);

/**
 * @brief Returns descriptive information for a product feature (ANSI).
 * @param h_product Windows Installer handle `h_product` referencing the target session, database, view, or record.
 * @param sz_feature Null-terminated ANSI string parameter `sz_feature`.
 * @param lp_attributes In/out or output pointer `lp_attributes` of type `uint32_t*`.
 * @param lp_title_buf Caller-allocated ANSI output buffer `lp_title_buf` (or NULL when querying length).
 * @param pcch_title_buf In/out or output pointer `pcch_title_buf` of type `uint32_t*`.
 * @param lp_help_buf Caller-allocated ANSI output buffer `lp_help_buf` (or NULL when querying length).
 * @param pcch_help_buf In/out or output pointer `pcch_help_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureInfoA(MSIHANDLE h_product, const char* sz_feature, uint32_t* lp_attributes, char* lp_title_buf, uint32_t* pcch_title_buf, char* lp_help_buf, uint32_t* pcch_help_buf);

/**
 * @brief Returns descriptive information for a product feature (Unicode).
 * @param h_product Windows Installer handle `h_product` referencing the target session, database, view, or record.
 * @param sz_feature Null-terminated UTF-16LE string parameter `sz_feature`.
 * @param lp_attributes In/out or output pointer `lp_attributes` of type `uint32_t*`.
 * @param lp_title_buf Caller-allocated UTF-16LE output buffer `lp_title_buf` (or NULL when querying length).
 * @param pcch_title_buf In/out or output pointer `pcch_title_buf` of type `uint32_t*`.
 * @param lp_help_buf Caller-allocated UTF-16LE output buffer `lp_help_buf` (or NULL when querying length).
 * @param pcch_help_buf In/out or output pointer `pcch_help_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureInfoW(MSIHANDLE h_product, const uint16_t* sz_feature, uint32_t* lp_attributes, uint16_t* lp_title_buf, uint32_t* pcch_title_buf, uint16_t* lp_help_buf, uint32_t* pcch_help_buf);

/**
 * @brief Get current and action state for feature (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param piInstalled In/out or output pointer `piInstalled` of type `int32_t*`.
 * @param piAction In/out or output pointer `piAction` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureStateA(MSIHANDLE hInstall, const char* szFeature, int32_t* piInstalled, int32_t* piAction);

/**
 * @brief Get current and action state for feature (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param piInstalled In/out or output pointer `piInstalled` of type `int32_t*`.
 * @param piAction In/out or output pointer `piAction` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureStateW(MSIHANDLE hInstall, const uint16_t* szFeature, int32_t* piInstalled, int32_t* piAction);

/**
 * @brief Retrieves the usage metrics for a product feature (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param pdwUseCount In/out or output pointer `pdwUseCount` of type `uint32_t*`.
 * @param pwDateUsed Caller-allocated UTF-16LE output buffer `pwDateUsed` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureUsageA(const char* szProduct, const char* szFeature, uint32_t* pdwUseCount, uint16_t* pwDateUsed);

/**
 * @brief Retrieves the usage metrics for a product feature.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param pdwUseCount In/out or output pointer `pdwUseCount` of type `uint32_t*`.
 * @param pwDateUsed Caller-allocated UTF-16LE output buffer `pwDateUsed` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureUsageW(const uint16_t* szProduct, const uint16_t* szFeature, uint32_t* pdwUseCount, uint16_t* pwDateUsed);

/**
 * @brief Retrieve valid installation states for feature (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param dwInstallStates In/out or output pointer `dwInstallStates` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureValidStatesA(MSIHANDLE hInstall, const char* szFeature, uint32_t* dwInstallStates);

/**
 * @brief Retrieve valid installation states for feature (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param dwInstallStates In/out or output pointer `dwInstallStates` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFeatureValidStatesW(MSIHANDLE hInstall, const uint16_t* szFeature, uint32_t* dwInstallStates);

/**
 * @brief Returns the 128-bit MD5 hash of a file (ANSI).
 * @param szFilePath Null-terminated ANSI string parameter `szFilePath`.
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param pHash Output pointer `pHash` receiving the 128-bit `MSI_FILEHASHINFO` digest.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileHashA(const char* szFilePath, uint32_t dwOptions, MSI_FILEHASHINFO* pHash);

/**
 * @brief Returns the 128-bit MD5 hash of a file (Unicode).
 * @param szFilePath Null-terminated UTF-16LE string parameter `szFilePath`.
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param pHash Output pointer `pHash` receiving the 128-bit `MSI_FILEHASHINFO` digest.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileHashW(const uint16_t* szFilePath, uint32_t dwOptions, MSI_FILEHASHINFO* pHash);

/**
 * @brief Extracts a digital signature and related information from a file (ANSI).
 * @param szSignedObjectPath Null-terminated ANSI string parameter `szSignedObjectPath`.
 * @param dwFlags Numeric control flag, index, or state parameter `dwFlags` (`uint32_t`).
 * @param ppcCertContext Output pointer `ppcCertContext` receiving the requested interface or context pointer.
 * @param pbHashData In/out or output pointer `pbHashData` of type `uint8_t*`.
 * @param pcbHashData In/out or output pointer `pcbHashData` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileSignatureInformationA(const char* szSignedObjectPath, uint32_t dwFlags, void** ppcCertContext, uint8_t* pbHashData, uint32_t* pcbHashData);

/**
 * @brief Extracts a digital signature and related information from a file (Unicode).
 * @param szSignedObjectPath Null-terminated UTF-16LE string parameter `szSignedObjectPath`.
 * @param dwFlags Numeric control flag, index, or state parameter `dwFlags` (`uint32_t`).
 * @param ppcCertContext Output pointer `ppcCertContext` receiving the requested interface or context pointer.
 * @param pbHashData In/out or output pointer `pbHashData` of type `uint8_t*`.
 * @param pcbHashData In/out or output pointer `pcbHashData` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileSignatureInformationW(const uint16_t* szSignedObjectPath, uint32_t dwFlags, void** ppcCertContext, uint8_t* pbHashData, uint32_t* pcbHashData);

/**
 * @brief Extract PE file version (ANSI).
 * @param szFilePath Null-terminated ANSI string parameter `szFilePath`.
 * @param szVersionPath Caller-allocated ANSI output buffer `szVersionPath` (or NULL when querying length).
 * @param pcchVersionPath In/out or output pointer `pcchVersionPath` of type `uint32_t*`.
 * @param szLangPath Caller-allocated ANSI output buffer `szLangPath` (or NULL when querying length).
 * @param pcchLangPath In/out or output pointer `pcchLangPath` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileVersionA(const char* szFilePath, char* szVersionPath, uint32_t* pcchVersionPath, char* szLangPath, uint32_t* pcchLangPath);

/**
 * @brief Extract PE file version (Unicode).
 * @param szFilePath Null-terminated UTF-16LE string parameter `szFilePath`.
 * @param szVersionPath Caller-allocated UTF-16LE output buffer `szVersionPath` (or NULL when querying length).
 * @param pcchVersionPath In/out or output pointer `pcchVersionPath` of type `uint32_t*`.
 * @param szLangPath Caller-allocated UTF-16LE output buffer `szLangPath` (or NULL when querying length).
 * @param pcchLangPath In/out or output pointer `pcchLangPath` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetFileVersionW(const uint16_t* szFilePath, uint16_t* szVersionPath, uint32_t* pcchVersionPath, uint16_t* szLangPath, uint32_t* pcchLangPath);

/**
 * @brief Retrieves the language for the current installation session.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint16_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint16_t MSI_WINAPI MsiGetLanguage(MSIHANDLE hInstall);

/**
 * @brief Returns the error record that was last recorded on the calling thread, and clears the stored error record.
 * @return Allocated `MSIHANDLE`, or `0` (`MSI_NULL_HANDLE`) on failure.
 */
MSIHANDLE MSI_WINAPI MsiGetLastErrorRecord(void);

/**
 * @brief Retrieves the internal engine mode flags (`MSIRUNMODE_*`) for an active installation session.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param eRunMode Numeric control flag, index, or state parameter `eRunMode` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetMode(MSIHANDLE hInstall, uint32_t eRunMode);

/**
 * @brief Provides a list of the files updated by a list of patches (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szPatchPackages Null-terminated ANSI string parameter `szPatchPackages`.
 * @param pcFiles In/out or output pointer `pcFiles` of type `uint32_t*`.
 * @param phpFileRecords Output pointer receiving the allocated or resolved `phpFileRecords` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchFileListA(const char* szProductCode, const char* szPatchPackages, uint32_t* pcFiles, MSIHANDLE** phpFileRecords);

/**
 * @brief Provides a list of the files updated by a list of patches (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szPatchPackages Null-terminated UTF-16LE string parameter `szPatchPackages`.
 * @param pcFiles In/out or output pointer `pcFiles` of type `uint32_t*`.
 * @param phpFileRecords Output pointer receiving the allocated or resolved `phpFileRecords` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchFileListW(const uint16_t* szProductCode, const uint16_t* szPatchPackages, uint32_t* pcFiles, MSIHANDLE** phpFileRecords);

/**
 * @brief Returns information about a patch (ANSI).
 * @param szPatch Null-terminated ANSI string parameter `szPatch`.
 * @param szAttribute Null-terminated ANSI string parameter `szAttribute`.
 * @param lpValueBuf Caller-allocated ANSI output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchInfoA(const char* szPatch, const char* szAttribute, char* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves information about the application of a patch to a specified instance of a product (ANSI).
 * @param szPatchCode Null-terminated ANSI string parameter `szPatchCode`.
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szProperty Null-terminated ANSI string parameter `szProperty`.
 * @param lpValueBuf Caller-allocated ANSI output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchInfoExA(const char* szPatchCode, const char* szProductCode, const char* szUserSid, uint32_t dwContext, const char* szProperty, char* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves information about the application of a patch to a specified instance of a product (Unicode).
 * @param szPatchCode Null-terminated UTF-16LE string parameter `szPatchCode`.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szProperty Null-terminated UTF-16LE string parameter `szProperty`.
 * @param lpValueBuf Caller-allocated UTF-16LE output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchInfoExW(const uint16_t* szPatchCode, const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, const uint16_t* szProperty, uint16_t* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Returns information about a patch (Unicode).
 * @param szPatch Null-terminated UTF-16LE string parameter `szPatch`.
 * @param szAttribute Null-terminated UTF-16LE string parameter `szAttribute`.
 * @param lpValueBuf Caller-allocated UTF-16LE output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPatchInfoW(const uint16_t* szPatch, const uint16_t* szAttribute, uint16_t* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Returns the product code of a registered component (ANSI).
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param lpBuf39 Caller-allocated ANSI output buffer `lpBuf39` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductCodeA(const char* szComponent, char* lpBuf39);

/**
 * @brief Gets the product code from a package code (ANSI). This is an unimplemented stub.
 * @param szPackagePath Null-terminated ANSI string parameter `szPackagePath`.
 * @param szProductCode Caller-allocated ANSI output buffer `szProductCode` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductCodeFromPackageCodeA(const char* szPackagePath, char* szProductCode);

/**
 * @brief Gets the product code from a package code (Unicode). This is an unimplemented stub.
 * @param szPackagePath Null-terminated UTF-16LE string parameter `szPackagePath`.
 * @param szProductCode Caller-allocated UTF-16LE output buffer `szProductCode` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductCodeFromPackageCodeW(const uint16_t* szPackagePath, uint16_t* szProductCode);

/**
 * @brief Returns the product code of a registered component (Unicode).
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param lpBuf39 Caller-allocated UTF-16LE output buffer `lpBuf39` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductCodeW(const uint16_t* szComponent, uint16_t* lpBuf39);

/**
 * @brief Returns product information (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szAttribute Null-terminated ANSI string parameter `szAttribute`.
 * @param lpValueBuf Caller-allocated ANSI output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoA(const char* szProduct, const char* szAttribute, char* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Returns product information for published and installed products (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szProperty Null-terminated ANSI string parameter `szProperty`.
 * @param szValue Caller-allocated ANSI output buffer `szValue` (or NULL when querying length).
 * @param pcchValue In/out or output pointer `pcchValue` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoExA(const char* szProductCode, const char* szUserSid, uint32_t dwContext, const char* szProperty, char* szValue, uint32_t* pcchValue);

/**
 * @brief Returns product information for published and installed products (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szProperty Null-terminated UTF-16LE string parameter `szProperty`.
 * @param szValue Caller-allocated UTF-16LE output buffer `szValue` (or NULL when querying length).
 * @param pcchValue In/out or output pointer `pcchValue` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoExW(const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, const uint16_t* szProperty, uint16_t* szValue, uint32_t* pcchValue);

/**
 * @brief Gets product information from a script (ANSI). This is an unimplemented stub.
 * @param szScriptFile Null-terminated ANSI string parameter `szScriptFile`.
 * @param lpProductBuf39 Caller-allocated ANSI output buffer `lpProductBuf39` (or NULL when querying length).
 * @param plgidLanguage Caller-allocated UTF-16LE output buffer `plgidLanguage` (or NULL when querying length).
 * @param pdwVersion In/out or output pointer `pdwVersion` of type `uint32_t*`.
 * @param lpNameBuf Caller-allocated ANSI output buffer `lpNameBuf` (or NULL when querying length).
 * @param pcchNameBuf In/out or output pointer `pcchNameBuf` of type `uint32_t*`.
 * @param lpPackageBuf Caller-allocated ANSI output buffer `lpPackageBuf` (or NULL when querying length).
 * @param pcchPackageBuf In/out or output pointer `pcchPackageBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoFromScriptA(const char* szScriptFile, char* lpProductBuf39, uint16_t* plgidLanguage, uint32_t* pdwVersion, char* lpNameBuf, uint32_t* pcchNameBuf, char* lpPackageBuf, uint32_t* pcchPackageBuf);

/**
 * @brief Gets product information from a script (Unicode). This is an unimplemented stub.
 * @param szScriptFile Null-terminated UTF-16LE string parameter `szScriptFile`.
 * @param lpProductBuf39 Caller-allocated UTF-16LE output buffer `lpProductBuf39` (or NULL when querying length).
 * @param plgidLanguage Caller-allocated UTF-16LE output buffer `plgidLanguage` (or NULL when querying length).
 * @param pdwVersion In/out or output pointer `pdwVersion` of type `uint32_t*`.
 * @param lpNameBuf Caller-allocated UTF-16LE output buffer `lpNameBuf` (or NULL when querying length).
 * @param pcchNameBuf In/out or output pointer `pcchNameBuf` of type `uint32_t*`.
 * @param lpPackageBuf Caller-allocated UTF-16LE output buffer `lpPackageBuf` (or NULL when querying length).
 * @param pcchPackageBuf In/out or output pointer `pcchPackageBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoFromScriptW(const uint16_t* szScriptFile, uint16_t* lpProductBuf39, uint16_t* plgidLanguage, uint32_t* pdwVersion, uint16_t* lpNameBuf, uint32_t* pcchNameBuf, uint16_t* lpPackageBuf, uint32_t* pcchPackageBuf);

/**
 * @brief Returns product information (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szAttribute Null-terminated UTF-16LE string parameter `szAttribute`.
 * @param lpValueBuf Caller-allocated UTF-16LE output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductInfoW(const uint16_t* szProduct, const uint16_t* szAttribute, uint16_t* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves the value of a property from a product database (ANSI).
 * @param hProduct Windows Installer handle `hProduct` referencing the target session, database, view, or record.
 * @param szProperty Null-terminated ANSI string parameter `szProperty`.
 * @param szValueBuf Caller-allocated ANSI output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductPropertyA(MSIHANDLE hProduct, const char* szProperty, char* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves the value of a property from a product database (Unicode).
 * @param hProduct Windows Installer handle `hProduct` referencing the target session, database, view, or record.
 * @param szProperty Null-terminated UTF-16LE string parameter `szProperty`.
 * @param szValueBuf Caller-allocated UTF-16LE output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetProductPropertyW(MSIHANDLE hProduct, const uint16_t* szProperty, uint16_t* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves the value of an installer property in ANSI (`A`).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szName Null-terminated ANSI string parameter `szName`.
 * @param szValueBuf Caller-allocated ANSI output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPropertyA(MSIHANDLE hInstall, const char* szName, char* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Retrieves the value of an installer property in Unicode (`W`).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szName Null-terminated UTF-16LE string parameter `szName`.
 * @param szValueBuf Caller-allocated UTF-16LE output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetPropertyW(MSIHANDLE hInstall, const uint16_t* szName, uint16_t* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Examines a shortcut and returns its product, feature name, and component if available.
 * @param sz_shortcut_target Null-terminated ANSI string parameter `sz_shortcut_target`.
 * @param sz_product_code Caller-allocated ANSI output buffer `sz_product_code` (or NULL when querying length).
 * @param sz_feature_id Caller-allocated ANSI output buffer `sz_feature_id` (or NULL when querying length).
 * @param sz_component_code Caller-allocated ANSI output buffer `sz_component_code` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetShortcutTargetA(const char* sz_shortcut_target, char* sz_product_code, char* sz_feature_id, char* sz_component_code);

/**
 * @brief Examines a shortcut and returns its product, feature name, and component if available.
 * @param sz_shortcut_target Null-terminated UTF-16LE string parameter `sz_shortcut_target`.
 * @param sz_product_code Caller-allocated UTF-16LE output buffer `sz_product_code` (or NULL when querying length).
 * @param sz_feature_id Caller-allocated UTF-16LE output buffer `sz_feature_id` (or NULL when querying length).
 * @param sz_component_code Caller-allocated UTF-16LE output buffer `sz_component_code` (or NULL when querying length).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetShortcutTargetW(const uint16_t* sz_shortcut_target, uint16_t* sz_product_code, uint16_t* sz_feature_id, uint16_t* sz_component_code);

/**
 * @brief Retrieves the full source path for a folder in the Directory table (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated ANSI string parameter `szFolder`.
 * @param szPathBuf Caller-allocated ANSI output buffer `szPathBuf` (or NULL when querying length).
 * @param pcchPathBuf In/out or output pointer `pcchPathBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetSourcePathA(MSIHANDLE hInstall, const char* szFolder, char* szPathBuf, uint32_t* pcchPathBuf);

/**
 * @brief Retrieves the full source path for a folder in the Directory table (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated UTF-16LE string parameter `szFolder`.
 * @param szPathBuf Caller-allocated UTF-16LE output buffer `szPathBuf` (or NULL when querying length).
 * @param pcchPathBuf In/out or output pointer `pcchPathBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetSourcePathW(MSIHANDLE hInstall, const uint16_t* szFolder, uint16_t* szPathBuf, uint32_t* pcchPathBuf);

/**
 * @brief Obtains a handle for the `\005SummaryInformation` stream for a Windows Installer database (ANSI).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szDatabasePath Null-terminated ANSI string parameter `szDatabasePath`.
 * @param uiUpdateCount Numeric control flag, index, or state parameter `uiUpdateCount` (`uint32_t`).
 * @param phSummaryInfo Output pointer receiving the allocated or resolved `phSummaryInfo` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetSummaryInformationA(MSIHANDLE hDatabase, const char* szDatabasePath, uint32_t uiUpdateCount, MSIHANDLE* phSummaryInfo);

/**
 * @brief Obtains a handle for the `\005SummaryInformation` stream for a Windows Installer database (Unicode).
 * @param hDatabase Windows Installer handle `hDatabase` referencing the target session, database, view, or record.
 * @param szDatabasePath Null-terminated UTF-16LE string parameter `szDatabasePath`.
 * @param uiUpdateCount Numeric control flag, index, or state parameter `uiUpdateCount` (`uint32_t`).
 * @param phSummaryInfo Output pointer receiving the allocated or resolved `phSummaryInfo` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetSummaryInformationW(MSIHANDLE hDatabase, const uint16_t* szDatabasePath, uint32_t uiUpdateCount, MSIHANDLE* phSummaryInfo);

/**
 * @brief Retrieves the full target path for a folder in the Directory table (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated ANSI string parameter `szFolder`.
 * @param szPathBuf Caller-allocated ANSI output buffer `szPathBuf` (or NULL when querying length).
 * @param pcchPathBuf In/out or output pointer `pcchPathBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetTargetPathA(MSIHANDLE hInstall, const char* szFolder, char* szPathBuf, uint32_t* pcchPathBuf);

/**
 * @brief Retrieves the full target path for a folder in the Directory table (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated UTF-16LE string parameter `szFolder`.
 * @param szPathBuf Caller-allocated UTF-16LE output buffer `szPathBuf` (or NULL when querying length).
 * @param pcchPathBuf In/out or output pointer `pcchPathBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiGetTargetPathW(MSIHANDLE hInstall, const uint16_t* szFolder, uint16_t* szPathBuf, uint32_t* pcchPathBuf);

/**
 * @brief Retrieves registered user information (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param lpUserNameBuf Caller-allocated ANSI output buffer `lpUserNameBuf` (or NULL when querying length).
 * @param pcchUserNameBuf In/out or output pointer `pcchUserNameBuf` of type `uint32_t*`.
 * @param lpOrgNameBuf Caller-allocated ANSI output buffer `lpOrgNameBuf` (or NULL when querying length).
 * @param pcchOrgNameBuf In/out or output pointer `pcchOrgNameBuf` of type `uint32_t*`.
 * @param lpSerialBuf Caller-allocated ANSI output buffer `lpSerialBuf` (or NULL when querying length).
 * @param pcchSerialBuf In/out or output pointer `pcchSerialBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetUserInfoA(const char* szProduct, char* lpUserNameBuf, uint32_t* pcchUserNameBuf, char* lpOrgNameBuf, uint32_t* pcchOrgNameBuf, char* lpSerialBuf, uint32_t* pcchSerialBuf);

/**
 * @brief Retrieves registered user information (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param lpUserNameBuf Caller-allocated UTF-16LE output buffer `lpUserNameBuf` (or NULL when querying length).
 * @param pcchUserNameBuf In/out or output pointer `pcchUserNameBuf` of type `uint32_t*`.
 * @param lpOrgNameBuf Caller-allocated UTF-16LE output buffer `lpOrgNameBuf` (or NULL when querying length).
 * @param pcchOrgNameBuf In/out or output pointer `pcchOrgNameBuf` of type `uint32_t*`.
 * @param lpSerialBuf Caller-allocated UTF-16LE output buffer `lpSerialBuf` (or NULL when querying length).
 * @param pcchSerialBuf In/out or output pointer `pcchSerialBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiGetUserInfoW(const uint16_t* szProduct, uint16_t* lpUserNameBuf, uint32_t* pcchUserNameBuf, uint16_t* lpOrgNameBuf, uint32_t* pcchOrgNameBuf, uint16_t* lpSerialBuf, uint32_t* pcchSerialBuf);

/**
 * @brief Installs files that are unexpectedly missing (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallMissingComponentA(const char* szProduct, const char* szComponent, int32_t eInstallState);

/**
 * @brief Installs files that are unexpectedly missing.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param eInstallState Numeric control flag, index, or state parameter `eInstallState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallMissingComponentW(const uint16_t* szProduct, const uint16_t* szComponent, int32_t eInstallState);

/**
 * @brief Installs a missing file (ANSI). This is an unimplemented stub.
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFile Null-terminated ANSI string parameter `szFile`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallMissingFileA(const char* szProduct, const char* szFile);

/**
 * @brief Installs a missing file (Unicode). This is an unimplemented stub.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFile Null-terminated UTF-16LE string parameter `szFile`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallMissingFileW(const uint16_t* szProduct, const uint16_t* szFile);

/**
 * @brief Installs or uninstalls a product (ANSI).
 * @param szPackagePath Null-terminated ANSI string parameter `szPackagePath`.
 * @param szCommandLine Null-terminated ANSI string parameter `szCommandLine`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallProductA(const char* szPackagePath, const char* szCommandLine);

/**
 * @brief Installs or uninstalls a product (Unicode).
 * @param szPackagePath Null-terminated UTF-16LE string parameter `szPackagePath`.
 * @param szCommandLine Null-terminated UTF-16LE string parameter `szCommandLine`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInstallProductW(const uint16_t* szPackagePath, const uint16_t* szCommandLine);

/**
 * @brief Invalidates the feature cache. This is an unimplemented stub.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiInvalidateFeatureCache(void);

/**
 * @brief Determines whether the product is installed with elevated privileges (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param pfElevated In/out or output pointer `pfElevated` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiIsProductElevatedA(const char* szProduct, int32_t* pfElevated);

/**
 * @brief Determines whether the product is installed with elevated privileges (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param pfElevated In/out or output pointer `pfElevated` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiIsProductElevatedW(const uint16_t* szProduct, int32_t* pfElevated);

/**
 * @brief Joins a transaction.
 * @param hTransactionHandle Windows Installer handle `hTransactionHandle` referencing the target session, database, view, or record.
 * @param dwTransactionAttributes Numeric control flag, index, or state parameter `dwTransactionAttributes` (`uint32_t`).
 * @param phChangeOfOwnerEvent Output pointer `phChangeOfOwnerEvent` receiving the requested interface or context pointer.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiJoinTransaction(MSIHANDLE hTransactionHandle, uint32_t dwTransactionAttributes, void** phChangeOfOwnerEvent);

/**
 * @brief Load localized string from resources (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param uStringID Numeric control flag, index, or state parameter `uStringID` (`uint32_t`).
 * @param lpValueBuf Caller-allocated ANSI output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiLoadStringA(MSIHANDLE hInstall, uint32_t uStringID, char* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Load localized string from resources (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param uStringID Numeric control flag, index, or state parameter `uStringID` (`uint32_t`).
 * @param lpValueBuf Caller-allocated UTF-16LE output buffer `lpValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiLoadStringW(MSIHANDLE hInstall, uint32_t uStringID, uint16_t* lpValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Returns the full path to an installed component without installing it.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param lpPathBuf Caller-allocated ANSI output buffer `lpPathBuf` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiLocateComponentA(const char* szComponent, char* lpPathBuf, uint32_t* pcchBuf);

/**
 * @brief Returns the full path to an installed component without installing it.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param lpPathBuf Caller-allocated UTF-16LE output buffer `lpPathBuf` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiLocateComponentW(const uint16_t* szComponent, uint16_t* lpPathBuf, uint32_t* pcchBuf);

/**
 * @brief Displays a message box using ANSI strings.
 * @param h_wnd Opaque window, automation, callback context, or transaction pointer `h_wnd`.
 * @param sz_text Null-terminated ANSI string parameter `sz_text`.
 * @param sz_caption Null-terminated ANSI string parameter `sz_caption`.
 * @param u_type Numeric control flag, index, or state parameter `u_type` (`uint32_t`).
 * @param w_language_id Numeric control flag, index, or state parameter `w_language_id` (`uint16_t`).
 * @param fdw_options Numeric control flag, index, or state parameter `fdw_options` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiMessageBoxA(void* h_wnd, const char* sz_text, const char* sz_caption, uint32_t u_type, uint16_t w_language_id, uint32_t fdw_options);

/**
 * @brief Displays a message box (ANSI).
 * @param hWndParent Opaque window, automation, callback context, or transaction pointer `hWndParent`.
 * @param szText Null-terminated ANSI string parameter `szText`.
 * @param szCaption Null-terminated ANSI string parameter `szCaption`.
 * @param uType Numeric control flag, index, or state parameter `uType` (`uint32_t`).
 * @param wLanguageId Numeric control flag, index, or state parameter `wLanguageId` (`uint16_t`).
 * @param dwMilliseconds Numeric control flag, index, or state parameter `dwMilliseconds` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiMessageBoxExA(void* hWndParent, const char* szText, const char* szCaption, uint32_t uType, uint16_t wLanguageId, uint32_t dwMilliseconds);

/**
 * @brief Displays a message box (Unicode).
 * @param hWndParent Opaque window, automation, callback context, or transaction pointer `hWndParent`.
 * @param szText Null-terminated UTF-16LE string parameter `szText`.
 * @param szCaption Null-terminated UTF-16LE string parameter `szCaption`.
 * @param uType Numeric control flag, index, or state parameter `uType` (`uint32_t`).
 * @param wLanguageId Numeric control flag, index, or state parameter `wLanguageId` (`uint16_t`).
 * @param dwMilliseconds Numeric control flag, index, or state parameter `dwMilliseconds` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiMessageBoxExW(void* hWndParent, const uint16_t* szText, const uint16_t* szCaption, uint32_t uType, uint16_t wLanguageId, uint32_t dwMilliseconds);

/**
 * @brief Displays a message box using Unicode strings.
 * @param h_wnd Opaque window, automation, callback context, or transaction pointer `h_wnd`.
 * @param sz_text Null-terminated UTF-16LE string parameter `sz_text`.
 * @param sz_caption Null-terminated UTF-16LE string parameter `sz_caption`.
 * @param u_type Numeric control flag, index, or state parameter `u_type` (`uint32_t`).
 * @param w_language_id Numeric control flag, index, or state parameter `w_language_id` (`uint16_t`).
 * @param fdw_options Numeric control flag, index, or state parameter `fdw_options` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiMessageBoxW(void* h_wnd, const uint16_t* sz_text, const uint16_t* sz_caption, uint32_t u_type, uint16_t w_language_id, uint32_t fdw_options);

/**
 * @brief Notifies SID change (ANSI). This is an unimplemented stub.
 * @param pOldSid Null-terminated ANSI string parameter `pOldSid`.
 * @param pNewSid Null-terminated ANSI string parameter `pNewSid`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiNotifySidChangeA(const char* pOldSid, const char* pNewSid);

/**
 * @brief Notifies SID change (Unicode). This is an unimplemented stub.
 * @param pOldSid Null-terminated UTF-16LE string parameter `pOldSid`.
 * @param pNewSid Null-terminated UTF-16LE string parameter `pNewSid`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiNotifySidChangeW(const uint16_t* pOldSid, const uint16_t* pNewSid);

/**
 * @brief Opens a database for data access in ANSI (`A`).
 * @param szDatabasePath Null-terminated ANSI string parameter `szDatabasePath`.
 * @param szPersist Null-terminated ANSI string parameter `szPersist`.
 * @param phDatabase Output pointer receiving the allocated or resolved `phDatabase` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenDatabaseA(const char* szDatabasePath, const char* szPersist, MSIHANDLE* phDatabase);

/**
 * @brief Opens a database for data access in Unicode (`W`).
 * @param szDatabasePath Null-terminated UTF-16LE string parameter `szDatabasePath`.
 * @param szPersist Null-terminated UTF-16LE string parameter `szPersist`.
 * @param phDatabase Output pointer receiving the allocated or resolved `phDatabase` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenDatabaseW(const uint16_t* szDatabasePath, const uint16_t* szPersist, MSIHANDLE* phDatabase);

/**
 * @brief Opens a Windows Installer package for use with functions that access the product database in ANSI (`A`).
 * @param szPackagePath Null-terminated ANSI string parameter `szPackagePath`.
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenPackageA(const char* szPackagePath, MSIHANDLE* hProduct);

/**
 * @brief Opens a Windows Installer package with advanced options (ANSI).
 * @param szPackagePath Null-terminated ANSI string parameter `szPackagePath`.
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenPackageExA(const char* szPackagePath, uint32_t dwOptions, MSIHANDLE* hProduct);

/**
 * @brief Opens a Windows Installer package with advanced options (Unicode).
 * @param szPackagePath Null-terminated UTF-16LE string parameter `szPackagePath`.
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenPackageExW(const uint16_t* szPackagePath, uint32_t dwOptions, MSIHANDLE* hProduct);

/**
 * @brief Opens a Windows Installer package for use with functions that access the product database in Unicode (`W`).
 * @param szPackagePath Null-terminated UTF-16LE string parameter `szPackagePath`.
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenPackageW(const uint16_t* szPackagePath, MSIHANDLE* hProduct);

/**
 * @brief Opens a product for use with functions that access the product database in ANSI (`A`).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenProductA(const char* szProduct, MSIHANDLE* hProduct);

/**
 * @brief Opens a product for use with functions that access the product database in Unicode (`W`).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param hProduct Output pointer receiving the allocated or resolved `hProduct` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiOpenProductW(const uint16_t* szProduct, MSIHANDLE* hProduct);

/**
 * @brief Previews a billboard within a preview dialog (ANSI).
 * @param hPreview Windows Installer handle `hPreview` referencing the target session, database, view, or record.
 * @param szControlName Null-terminated ANSI string parameter `szControlName`.
 * @param szBillboard Null-terminated ANSI string parameter `szBillboard`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewBillboardA(MSIHANDLE hPreview, const char* szControlName, const char* szBillboard);

/**
 * @brief Previews a billboard within a preview dialog (Unicode).
 * @param hPreview Windows Installer handle `hPreview` referencing the target session, database, view, or record.
 * @param szControlName Null-terminated UTF-16LE string parameter `szControlName`.
 * @param szBillboard Null-terminated UTF-16LE string parameter `szBillboard`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewBillboardW(MSIHANDLE hPreview, const uint16_t* szControlName, const uint16_t* szBillboard);

/**
 * @brief Previews a dialog box (ANSI).
 * @param hPreview Windows Installer handle `hPreview` referencing the target session, database, view, or record.
 * @param szDialogName Null-terminated ANSI string parameter `szDialogName`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewDialogA(MSIHANDLE hPreview, const char* szDialogName);

/**
 * @brief Previews a dialog using an ANSI dialog name.
 * @param h_preview Opaque window, automation, callback context, or transaction pointer `h_preview`.
 * @param sz_dialog_name Null-terminated ANSI string parameter `sz_dialog_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewDialogA_(void* h_preview, const char* sz_dialog_name);

/**
 * @brief Previews a dialog box.
 * @param hPreview Windows Installer handle `hPreview` referencing the target session, database, view, or record.
 * @param szDialogName Null-terminated UTF-16LE string parameter `szDialogName`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewDialogW(MSIHANDLE hPreview, const uint16_t* szDialogName);

/**
 * @brief Previews a dialog using a Unicode dialog name.
 * @param h_preview Opaque window, automation, callback context, or transaction pointer `h_preview`.
 * @param sz_dialog_name Null-terminated UTF-16LE string parameter `sz_dialog_name`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiPreviewDialogW_(void* h_preview, const uint16_t* sz_dialog_name);

/**
 * @brief Processes an advertise script using an ANSI file path.
 * @param sz_script_file Null-terminated ANSI string parameter `sz_script_file`.
 * @param sz_icon_folder Null-terminated ANSI string parameter `sz_icon_folder`.
 * @param h_reg_data Opaque window, automation, callback context, or transaction pointer `h_reg_data`.
 * @param f_shortcuts Numeric control flag, index, or state parameter `f_shortcuts` (`int32_t`).
 * @param f_remove_items Numeric control flag, index, or state parameter `f_remove_items` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProcessAdvertiseScriptA(const char* sz_script_file, const char* sz_icon_folder, void* h_reg_data, int32_t f_shortcuts, int32_t f_remove_items);

/**
 * @brief Processes an advertise script using a Unicode file path.
 * @param sz_script_file Null-terminated UTF-16LE string parameter `sz_script_file`.
 * @param sz_icon_folder Null-terminated UTF-16LE string parameter `sz_icon_folder`.
 * @param h_reg_data Opaque window, automation, callback context, or transaction pointer `h_reg_data`.
 * @param f_shortcuts Numeric control flag, index, or state parameter `f_shortcuts` (`int32_t`).
 * @param f_remove_items Numeric control flag, index, or state parameter `f_remove_items` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProcessAdvertiseScriptW(const uint16_t* sz_script_file, const uint16_t* sz_icon_folder, void* h_reg_data, int32_t f_shortcuts, int32_t f_remove_items);

/**
 * @brief Sends an installer message record to registered external UI callbacks, logger, and internal UI.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param eMessageType Numeric control flag, index, or state parameter `eMessageType` (`uint32_t`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiProcessMessage(MSIHANDLE hInstall, uint32_t eMessageType, MSIHANDLE hRecord);

/**
 * @brief Returns the full assembly path, performing any necessary installation.
 * @param sz_assembly_name Null-terminated ANSI string parameter `sz_assembly_name`.
 * @param sz_app_context Null-terminated ANSI string parameter `sz_app_context`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param dw_assembly_info Numeric control flag, index, or state parameter `dw_assembly_info` (`uint32_t`).
 * @param lp_path_buf Caller-allocated ANSI output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideAssemblyA(const char* sz_assembly_name, const char* sz_app_context, uint32_t dw_install_mode, uint32_t dw_assembly_info, char* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full assembly path, performing any necessary installation.
 * @param sz_assembly_name Null-terminated UTF-16LE string parameter `sz_assembly_name`.
 * @param sz_app_context Null-terminated UTF-16LE string parameter `sz_app_context`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param dw_assembly_info Numeric control flag, index, or state parameter `dw_assembly_info` (`uint32_t`).
 * @param lp_path_buf Caller-allocated UTF-16LE output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideAssemblyW(const uint16_t* sz_assembly_name, const uint16_t* sz_app_context, uint32_t dw_install_mode, uint32_t dw_assembly_info, uint16_t* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path, performing any necessary installation.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_feature Null-terminated ANSI string parameter `sz_feature`.
 * @param sz_component Null-terminated ANSI string parameter `sz_component`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param lp_path_buf Caller-allocated ANSI output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideComponentA(const char* sz_product, const char* sz_feature, const char* sz_component, uint32_t dw_install_mode, char* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path from a descriptor (ANSI).
 * @param sz_descriptor Null-terminated ANSI string parameter `sz_descriptor`.
 * @param lp_path_buf Caller-allocated ANSI output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @param pcch_args_offset In/out or output pointer `pcch_args_offset` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideComponentFromDescriptorA(const char* sz_descriptor, char* lp_path_buf, uint32_t* pcch_path_buf, uint32_t* pcch_args_offset);

/**
 * @brief Returns the full component path from a descriptor (Unicode).
 * @param sz_descriptor Null-terminated UTF-16LE string parameter `sz_descriptor`.
 * @param lp_path_buf Caller-allocated UTF-16LE output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @param pcch_args_offset In/out or output pointer `pcch_args_offset` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideComponentFromDescriptorW(const uint16_t* sz_descriptor, uint16_t* lp_path_buf, uint32_t* pcch_path_buf, uint32_t* pcch_args_offset);

/**
 * @brief Returns the full component path, performing any necessary installation.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_feature Null-terminated UTF-16LE string parameter `sz_feature`.
 * @param sz_component Null-terminated UTF-16LE string parameter `sz_component`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param lp_path_buf Caller-allocated UTF-16LE output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideComponentW(const uint16_t* sz_product, const uint16_t* sz_feature, const uint16_t* sz_component, uint32_t dw_install_mode, uint16_t* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path for a qualified component (ANSI).
 * @param sz_category Null-terminated ANSI string parameter `sz_category`.
 * @param sz_qualifier Null-terminated ANSI string parameter `sz_qualifier`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param lp_path_buf Caller-allocated ANSI output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideQualifiedComponentA(const char* sz_category, const char* sz_qualifier, uint32_t dw_install_mode, char* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path for a qualified component with advanced options (ANSI).
 * @param sz_category Null-terminated ANSI string parameter `sz_category`.
 * @param sz_qualifier Null-terminated ANSI string parameter `sz_qualifier`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param dw_unpublish_check Numeric control flag, index, or state parameter `dw_unpublish_check` (`uint32_t`).
 * @param dw_context Numeric control flag, index, or state parameter `dw_context` (`uint32_t`).
 * @param lp_path_buf Caller-allocated ANSI output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideQualifiedComponentExA(const char* sz_category, const char* sz_qualifier, uint32_t dw_install_mode, const char* sz_product, uint32_t dw_unpublish_check, uint32_t dw_context, char* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path for a qualified component with advanced options (Unicode).
 * @param sz_category Null-terminated UTF-16LE string parameter `sz_category`.
 * @param sz_qualifier Null-terminated UTF-16LE string parameter `sz_qualifier`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param dw_unpublish_check Numeric control flag, index, or state parameter `dw_unpublish_check` (`uint32_t`).
 * @param dw_context Numeric control flag, index, or state parameter `dw_context` (`uint32_t`).
 * @param lp_path_buf Caller-allocated UTF-16LE output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideQualifiedComponentExW(const uint16_t* sz_category, const uint16_t* sz_qualifier, uint32_t dw_install_mode, const uint16_t* sz_product, uint32_t dw_unpublish_check, uint32_t dw_context, uint16_t* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Returns the full component path for a qualified component (Unicode).
 * @param sz_category Null-terminated UTF-16LE string parameter `sz_category`.
 * @param sz_qualifier Null-terminated UTF-16LE string parameter `sz_qualifier`.
 * @param dw_install_mode Numeric control flag, index, or state parameter `dw_install_mode` (`uint32_t`).
 * @param lp_path_buf Caller-allocated UTF-16LE output buffer `lp_path_buf` (or NULL when querying length).
 * @param pcch_path_buf In/out or output pointer `pcch_path_buf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiProvideQualifiedComponentW(const uint16_t* sz_category, const uint16_t* sz_qualifier, uint32_t dw_install_mode, uint16_t* lp_path_buf, uint32_t* pcch_path_buf);

/**
 * @brief Queries the installed state of a component (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szComponentCode Null-terminated ANSI string parameter `szComponentCode`.
 * @param pdwState In/out or output pointer `pdwState` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryComponentStateA(const char* szProductCode, const char* szUserSid, uint32_t dwContext, const char* szComponentCode, int32_t* pdwState);

/**
 * @brief Queries the installed state of a component.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szComponentCode Null-terminated UTF-16LE string parameter `szComponentCode`.
 * @param pdwState In/out or output pointer `pdwState` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryComponentStateW(const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, const uint16_t* szComponentCode, int32_t* pdwState);

/**
 * @brief Returns the installed state for a product feature (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiQueryFeatureStateA(const char* szProduct, const char* szFeature);

/**
 * @brief Advanced feature state check (ANSI).
 * @param szProductCode Null-terminated ANSI string parameter `szProductCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param pdwState In/out or output pointer `pdwState` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryFeatureStateExA(const char* szProductCode, const char* szUserSid, uint32_t dwContext, const char* szFeature, uint32_t* pdwState);

/**
 * @brief Advanced feature state check (Unicode).
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param pdwState In/out or output pointer `pdwState` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryFeatureStateExW(const uint16_t* szProductCode, const uint16_t* szUserSid, uint32_t dwContext, const uint16_t* szFeature, uint32_t* pdwState);

/**
 * @brief Queries a feature state from a descriptor (ANSI). This is an unimplemented stub.
 * @param szDescriptor Null-terminated ANSI string parameter `szDescriptor`.
 * @param piInstallState In/out or output pointer `piInstallState` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryFeatureStateFromDescriptorA(const char* szDescriptor, int32_t* piInstallState);

/**
 * @brief Queries a feature state from a descriptor (Unicode). This is an unimplemented stub.
 * @param szDescriptor Null-terminated UTF-16LE string parameter `szDescriptor`.
 * @param piInstallState In/out or output pointer `piInstallState` of type `int32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiQueryFeatureStateFromDescriptorW(const uint16_t* szDescriptor, int32_t* piInstallState);

/**
 * @brief Returns the installed state for a product feature (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiQueryFeatureStateW(const uint16_t* szProduct, const uint16_t* szFeature);

/**
 * @brief Returns the installed state for a product (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiQueryProductStateA(const char* szProduct);

/**
 * @brief Returns the installed state for a product (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiQueryProductStateW(const uint16_t* szProduct);

/**
 * @brief Clears all fields in a record to `Null` while preserving the record's field count.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordClearData(MSIHANDLE hRecord);

/**
 * @brief Returns the length of a record field (`msi.spec` Ordinal 114).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param uiField Numeric control flag, index, or state parameter `uiField` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordDataSize(MSIHANDLE hRecord, uint32_t uiField);

/**
 * @brief Gets the number of fields in a record (`cParams`, excluding field `0`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordGetFieldCount(MSIHANDLE hRecord);

/**
 * @brief Gets an integer field from a record.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiRecordGetInteger(MSIHANDLE hRecord, uint32_t iField);

/**
 * @brief Gets a string field from a record in ANSI (`A`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szValueBuf Caller-allocated ANSI output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordGetStringA(MSIHANDLE hRecord, uint32_t iField, char* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Gets a string field from a record in Unicode (`W`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szValueBuf Caller-allocated UTF-16LE output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordGetStringW(MSIHANDLE hRecord, uint32_t iField, uint16_t* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Checks whether a field in a record is null or out of bounds.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiRecordIsNull(MSIHANDLE hRecord, uint32_t iField);

/**
 * @brief Reads bytes from a record binary stream field and advances its internal cursor.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szDataBuf Caller-allocated ANSI output buffer `szDataBuf` (or NULL when querying length).
 * @param pcbDataBuf In/out or output pointer `pcbDataBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordReadStream(MSIHANDLE hRecord, uint32_t iField, char* szDataBuf, uint32_t* pcbDataBuf);

/**
 * @brief Sets an integer field in a record.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param iValue Numeric control flag, index, or state parameter `iValue` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordSetInteger(MSIHANDLE hRecord, uint32_t iField, int32_t iValue);

/**
 * @brief Sets a record stream field from a file on disk, or resets the stream read cursor if `szFilePath` is `NULL` (ANSI).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szFilePath Null-terminated ANSI string parameter `szFilePath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordSetStreamA(MSIHANDLE hRecord, uint32_t iField, const char* szFilePath);

/**
 * @brief Sets a record stream field from a file on disk, or resets the stream read cursor if `szFilePath` is `NULL` (Unicode).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szFilePath Null-terminated UTF-16LE string parameter `szFilePath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordSetStreamW(MSIHANDLE hRecord, uint32_t iField, const uint16_t* szFilePath);

/**
 * @brief Sets a string field in a record in ANSI (`A`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szValue Null-terminated ANSI string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordSetStringA(MSIHANDLE hRecord, uint32_t iField, const char* szValue);

/**
 * @brief Sets a string field in a record in Unicode (`W`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @param iField Numeric control flag, index, or state parameter `iField` (`uint32_t`).
 * @param szValue Null-terminated UTF-16LE string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRecordSetStringW(MSIHANDLE hRecord, uint32_t iField, const uint16_t* szValue);

/**
 * @brief Reinstalls a feature (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param dwReinstallMode Numeric control flag, index, or state parameter `dwReinstallMode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallFeatureA(const char* szProduct, const char* szFeature, uint32_t dwReinstallMode);

/**
 * @brief Reinstalls a feature from a descriptor (ANSI). This is an unimplemented stub.
 * @param szDescriptor Null-terminated ANSI string parameter `szDescriptor`.
 * @param dwReinstallMode Numeric control flag, index, or state parameter `dwReinstallMode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallFeatureFromDescriptorA(const char* szDescriptor, uint32_t dwReinstallMode);

/**
 * @brief Reinstalls a feature from a descriptor (Unicode). This is an unimplemented stub.
 * @param szDescriptor Null-terminated UTF-16LE string parameter `szDescriptor`.
 * @param dwReinstallMode Numeric control flag, index, or state parameter `dwReinstallMode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallFeatureFromDescriptorW(const uint16_t* szDescriptor, uint32_t dwReinstallMode);

/**
 * @brief Reinstalls a feature (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param dwReinstallMode Numeric control flag, index, or state parameter `dwReinstallMode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallFeatureW(const uint16_t* szProduct, const uint16_t* szFeature, uint32_t dwReinstallMode);

/**
 * @brief Reinstalls a product.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_reinstall_mode Numeric control flag, index, or state parameter `sz_reinstall_mode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallProductA(const char* sz_product, uint32_t sz_reinstall_mode);

/**
 * @brief Reinstalls a product.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_reinstall_mode Numeric control flag, index, or state parameter `sz_reinstall_mode` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiReinstallProductW(const uint16_t* sz_product, uint32_t sz_reinstall_mode);

/**
 * @brief Removes one or more patches using ANSI strings.
 * @param sz_patch_list Null-terminated ANSI string parameter `sz_patch_list`.
 * @param sz_product_code Null-terminated ANSI string parameter `sz_product_code`.
 * @param e_uninstall_type Numeric control flag, index, or state parameter `e_uninstall_type` (`int32_t`).
 * @param sz_property_list Null-terminated ANSI string parameter `sz_property_list`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRemovePatchesA(const char* sz_patch_list, const char* sz_product_code, int32_t e_uninstall_type, const char* sz_property_list);

/**
 * @brief Removes one or more patches using Unicode strings.
 * @param sz_patch_list Null-terminated UTF-16LE string parameter `sz_patch_list`.
 * @param sz_product_code Null-terminated UTF-16LE string parameter `sz_product_code`.
 * @param e_uninstall_type Numeric control flag, index, or state parameter `e_uninstall_type` (`int32_t`).
 * @param sz_property_list Null-terminated UTF-16LE string parameter `sz_property_list`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiRemovePatchesW(const uint16_t* sz_patch_list, const uint16_t* sz_product_code, int32_t e_uninstall_type, const uint16_t* sz_property_list);

/**
 * @brief Executes another action sequence as described in the specified table (ANSI).
 * @param h_install Windows Installer handle `h_install` referencing the target session, database, view, or record.
 * @param sz_table Null-terminated ANSI string parameter `sz_table`.
 * @param i_sequence_mode Numeric control flag, index, or state parameter `i_sequence_mode` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSequenceA(MSIHANDLE h_install, const char* sz_table, int32_t i_sequence_mode);

/**
 * @brief Executes another action sequence as described in the specified table (Unicode).
 * @param h_install Windows Installer handle `h_install` referencing the target session, database, view, or record.
 * @param sz_table Null-terminated UTF-16LE string parameter `sz_table`.
 * @param i_sequence_mode Numeric control flag, index, or state parameter `i_sequence_mode` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSequenceW(MSIHANDLE h_install, const uint16_t* sz_table, int32_t i_sequence_mode);

/**
 * @brief Sets the installed state of a component (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated ANSI string parameter `szComponent`.
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetComponentStateA(MSIHANDLE hInstall, const char* szComponent, int32_t iState);

/**
 * @brief Sets the installed state of a component.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szComponent Null-terminated UTF-16LE string parameter `szComponent`.
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetComponentStateW(MSIHANDLE hInstall, const uint16_t* szComponent, int32_t iState);

/**
 * @brief Enables an external user interface handler in ANSI (`A`).
 * @param puiHandler External UI callback function pointer `puiHandler` (or NULL to clear).
 * @param dwMessageFilter Numeric control flag, index, or state parameter `dwMessageFilter` (`uint32_t`).
 * @param pvContext Opaque window, automation, callback context, or transaction pointer `pvContext`.
 * @return Previously registered UI handler callback pointer, or `NULL` if none.
 */
MsiInstallUIHandlerA MSI_WINAPI MsiSetExternalUIA(MsiInstallUIHandlerA puiHandler, uint32_t dwMessageFilter, void* pvContext);

/**
 * @brief Enables a record-based external user interface handler.
 * @param puiHandler External UI callback function pointer `puiHandler` (or NULL to clear).
 * @param dwMessageFilter Numeric control flag, index, or state parameter `dwMessageFilter` (`uint32_t`).
 * @param pvContext Opaque window, automation, callback context, or transaction pointer `pvContext`.
 * @param ppuiPrevHandler External UI callback function pointer `ppuiPrevHandler` (or NULL to clear).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetExternalUIRecord(MsiInstallUIHandlerRecord puiHandler, uint32_t dwMessageFilter, void* pvContext, MsiInstallUIHandlerRecord* ppuiPrevHandler);

/**
 * @brief Enables an external user interface handler in Unicode (`W`).
 * @param puiHandler External UI callback function pointer `puiHandler` (or NULL to clear).
 * @param dwMessageFilter Numeric control flag, index, or state parameter `dwMessageFilter` (`uint32_t`).
 * @param pvContext Opaque window, automation, callback context, or transaction pointer `pvContext`.
 * @return Previously registered UI handler callback pointer, or `NULL` if none.
 */
MsiInstallUIHandlerW MSI_WINAPI MsiSetExternalUIW(MsiInstallUIHandlerW puiHandler, uint32_t dwMessageFilter, void* pvContext);

/**
 * @brief Modifies the runtime attributes of a feature (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param dwAttributes Numeric control flag, index, or state parameter `dwAttributes` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetFeatureAttributesA(MSIHANDLE hInstall, const char* szFeature, uint32_t dwAttributes);

/**
 * @brief Modifies the runtime attributes of a feature (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param dwAttributes Numeric control flag, index, or state parameter `dwAttributes` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetFeatureAttributesW(MSIHANDLE hInstall, const uint16_t* szFeature, uint32_t dwAttributes);

/**
 * @brief Sets the installed state for a product feature (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetFeatureStateA(MSIHANDLE hInstall, const char* szFeature, int32_t iState);

/**
 * @brief Sets the installed state for a product feature (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param iState Numeric control flag, index, or state parameter `iState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetFeatureStateW(MSIHANDLE hInstall, const uint16_t* szFeature, int32_t iState);

/**
 * @brief Sets the installation level (`INSTALLLEVEL`) for a product installation session.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param iInstallLevel Numeric control flag, index, or state parameter `iInstallLevel` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetInstallLevel(MSIHANDLE hInstall, int32_t iInstallLevel);

/**
 * @brief Sets the internal user interface level and optional parent window handle.
 * @param dwUILevel Numeric control flag, index, or state parameter `dwUILevel` (`uint32_t`).
 * @param phWnd Output pointer `phWnd` receiving the requested interface or context pointer.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetInternalUI(uint32_t dwUILevel, void** phWnd);

/**
 * @brief Sets an internal engine mode flag (`MSIRUNMODE_*`) for an active installation session.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param eRunMode Numeric control flag, index, or state parameter `eRunMode` (`uint32_t`).
 * @param fState Numeric control flag, index, or state parameter `fState` (`int32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetMode(MSIHANDLE hInstall, uint32_t eRunMode, int32_t fState);

/**
 * @brief Sets the offline context (Unicode). This is an unimplemented stub.
 * @param dwFlags Numeric control flag, index, or state parameter `dwFlags` (`uint32_t`).
 * @param szDirectory Null-terminated UTF-16LE string parameter `szDirectory`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetOfflineContextW(uint32_t dwFlags, const uint16_t* szDirectory);

/**
 * @brief Sets the value of an installer property in ANSI (`A`).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szName Null-terminated ANSI string parameter `szName`.
 * @param szValue Null-terminated ANSI string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetPropertyA(MSIHANDLE hInstall, const char* szName, const char* szValue);

/**
 * @brief Sets the value of an installer property in Unicode (`W`).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szName Null-terminated UTF-16LE string parameter `szName`.
 * @param szValue Null-terminated UTF-16LE string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetPropertyW(MSIHANDLE hInstall, const uint16_t* szName, const uint16_t* szValue);

/**
 * @brief Sets the full target path for a folder in the Directory table (ANSI).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated ANSI string parameter `szFolder`.
 * @param szFolderPath Null-terminated ANSI string parameter `szFolderPath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetTargetPathA(MSIHANDLE hInstall, const char* szFolder, const char* szFolderPath);

/**
 * @brief Sets the full target path for a folder in the Directory table (Unicode).
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @param szFolder Null-terminated UTF-16LE string parameter `szFolder`.
 * @param szFolderPath Null-terminated UTF-16LE string parameter `szFolderPath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSetTargetPathW(MSIHANDLE hInstall, const uint16_t* szFolder, const uint16_t* szFolderPath);

/**
 * @brief Adds a physical media disk to the source list.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_user_name Null-terminated ANSI string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @param dw_disk_id Numeric control flag, index, or state parameter `dw_disk_id` (`uint32_t`).
 * @param sz_volume_label Null-terminated ANSI string parameter `sz_volume_label`.
 * @param sz_disk_prompt Null-terminated ANSI string parameter `sz_disk_prompt`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddMediaDiskA(const char* sz_product, const char* sz_user_name, uint32_t dw_reserved, uint32_t dw_disk_id, const char* sz_volume_label, const char* sz_disk_prompt);

/**
 * @brief Adds a physical media disk to the source list.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_user_name Null-terminated UTF-16LE string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @param dw_disk_id Numeric control flag, index, or state parameter `dw_disk_id` (`uint32_t`).
 * @param sz_volume_label Null-terminated UTF-16LE string parameter `sz_volume_label`.
 * @param sz_disk_prompt Null-terminated UTF-16LE string parameter `sz_disk_prompt`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddMediaDiskW(const uint16_t* sz_product, const uint16_t* sz_user_name, uint32_t dw_reserved, uint32_t dw_disk_id, const uint16_t* sz_volume_label, const uint16_t* sz_disk_prompt);

/**
 * @brief Adds a network source to the source list.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_user_name Null-terminated ANSI string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @param sz_source Null-terminated ANSI string parameter `sz_source`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddSourceA(const char* sz_product, const char* sz_user_name, uint32_t dw_reserved, const char* sz_source);

/**
 * @brief Adds a source ex A.
 * @param szProductCodeOrPatchCode Null-terminated ANSI string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param szSource Null-terminated ANSI string parameter `szSource`.
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddSourceExA(const char* szProductCodeOrPatchCode, const char* szUserSid, uint32_t dwContext, uint32_t dwOptions, const char* szSource, uint32_t dwIndex);

/**
 * @brief Adds a source ex W.
 * @param szProductCodeOrPatchCode Null-terminated UTF-16LE string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param szSource Null-terminated UTF-16LE string parameter `szSource`.
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddSourceExW(const uint16_t* szProductCodeOrPatchCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwOptions, const uint16_t* szSource, uint32_t dwIndex);

/**
 * @brief Adds a network source to the source list.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_user_name Null-terminated UTF-16LE string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @param sz_source Null-terminated UTF-16LE string parameter `sz_source`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListAddSourceW(const uint16_t* sz_product, const uint16_t* sz_user_name, uint32_t dw_reserved, const uint16_t* sz_source);

/**
 * @brief Clears the entire source list.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_user_name Null-terminated ANSI string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearAllA(const char* sz_product, const char* sz_user_name, uint32_t dw_reserved);

/**
 * @brief Clears all ex A.
 * @param szProductCodeOrPatchCode Null-terminated ANSI string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearAllExA(const char* szProductCodeOrPatchCode, const char* szUserSid, uint32_t dwContext, uint32_t dwOptions);

/**
 * @brief Clears all ex W.
 * @param szProductCodeOrPatchCode Null-terminated UTF-16LE string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearAllExW(const uint16_t* szProductCodeOrPatchCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwOptions);

/**
 * @brief Clears the entire source list.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_user_name Null-terminated UTF-16LE string parameter `sz_user_name`.
 * @param dw_reserved Numeric control flag, index, or state parameter `dw_reserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearAllW(const uint16_t* sz_product, const uint16_t* sz_user_name, uint32_t dw_reserved);

/**
 * @brief Clears a media disk from the source list (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szUserName Null-terminated ANSI string parameter `szUserName`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwDiskId Numeric control flag, index, or state parameter `dwDiskId` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearMediaDiskA(const char* szProduct, const char* szUserName, uint32_t dwContext, uint32_t dwOptions, uint32_t dwDiskId);

/**
 * @brief Clears a media disk from the source list (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szUserName Null-terminated UTF-16LE string parameter `szUserName`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwDiskId Numeric control flag, index, or state parameter `dwDiskId` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearMediaDiskW(const uint16_t* szProduct, const uint16_t* szUserName, uint32_t dwContext, uint32_t dwOptions, uint32_t dwDiskId);

/**
 * @brief Clears source A.
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szUserName Null-terminated ANSI string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @param szSource Null-terminated ANSI string parameter `szSource`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearSourceA(const char* szProduct, const char* szUserName, uint32_t dwReserved, const char* szSource);

/**
 * @brief Clears source W.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szUserName Null-terminated UTF-16LE string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @param szSource Null-terminated UTF-16LE string parameter `szSource`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListClearSourceW(const uint16_t* szProduct, const uint16_t* szUserName, uint32_t dwReserved, const uint16_t* szSource);

/**
 * @brief Enums media disks A.
 * @param szProductCodeOrPatchCode Null-terminated ANSI string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param pdwDiskId In/out or output pointer `pdwDiskId` of type `uint32_t*`.
 * @param szVolumeLabel Caller-allocated ANSI output buffer `szVolumeLabel` (or NULL when querying length).
 * @param pcchVolumeLabel In/out or output pointer `pcchVolumeLabel` of type `uint32_t*`.
 * @param szDiskPrompt Caller-allocated ANSI output buffer `szDiskPrompt` (or NULL when querying length).
 * @param pcchDiskPrompt In/out or output pointer `pcchDiskPrompt` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListEnumMediaDisksA(const char* szProductCodeOrPatchCode, const char* szUserSid, uint32_t dwContext, uint32_t dwOptions, uint32_t dwIndex, uint32_t* pdwDiskId, char* szVolumeLabel, uint32_t* pcchVolumeLabel, char* szDiskPrompt, uint32_t* pcchDiskPrompt);

/**
 * @brief Enums media disks W.
 * @param szProductCodeOrPatchCode Null-terminated UTF-16LE string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param pdwDiskId In/out or output pointer `pdwDiskId` of type `uint32_t*`.
 * @param szVolumeLabel Caller-allocated UTF-16LE output buffer `szVolumeLabel` (or NULL when querying length).
 * @param pcchVolumeLabel In/out or output pointer `pcchVolumeLabel` of type `uint32_t*`.
 * @param szDiskPrompt Caller-allocated UTF-16LE output buffer `szDiskPrompt` (or NULL when querying length).
 * @param pcchDiskPrompt In/out or output pointer `pcchDiskPrompt` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListEnumMediaDisksW(const uint16_t* szProductCodeOrPatchCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwOptions, uint32_t dwIndex, uint32_t* pdwDiskId, uint16_t* szVolumeLabel, uint32_t* pcchVolumeLabel, uint16_t* szDiskPrompt, uint32_t* pcchDiskPrompt);

/**
 * @brief Enums sources A.
 * @param szProductCodeOrPatchCode Null-terminated ANSI string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szSource Caller-allocated ANSI output buffer `szSource` (or NULL when querying length).
 * @param pcchSource In/out or output pointer `pcchSource` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListEnumSourcesA(const char* szProductCodeOrPatchCode, const char* szUserSid, uint32_t dwContext, uint32_t dwOptions, uint32_t dwIndex, char* szSource, uint32_t* pcchSource);

/**
 * @brief Enums sources W.
 * @param szProductCodeOrPatchCode Null-terminated UTF-16LE string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param dwIndex Numeric control flag, index, or state parameter `dwIndex` (`uint32_t`).
 * @param szSource Caller-allocated UTF-16LE output buffer `szSource` (or NULL when querying length).
 * @param pcchSource In/out or output pointer `pcchSource` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListEnumSourcesW(const uint16_t* szProductCodeOrPatchCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwOptions, uint32_t dwIndex, uint16_t* szSource, uint32_t* pcchSource);

/**
 * @brief Forces resolution A.
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szUserName Null-terminated ANSI string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListForceResolutionA(const char* szProduct, const char* szUserName, uint32_t dwReserved);

/**
 * @brief Forces source list resolution (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szUserName Null-terminated ANSI string parameter `szUserName`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListForceResolutionExA(const char* szProduct, const char* szUserName, uint32_t dwContext, uint32_t dwOptions);

/**
 * @brief Forces source list resolution (Unicode).
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szUserName Null-terminated UTF-16LE string parameter `szUserName`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListForceResolutionExW(const uint16_t* szProduct, const uint16_t* szUserName, uint32_t dwContext, uint32_t dwOptions);

/**
 * @brief Forces resolution W.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szUserName Null-terminated UTF-16LE string parameter `szUserName`.
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListForceResolutionW(const uint16_t* szProduct, const uint16_t* szUserName, uint32_t dwReserved);

/**
 * @brief Queries properties of the source list.
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_user_name Null-terminated ANSI string parameter `sz_user_name`.
 * @param dw_context Numeric control flag, index, or state parameter `dw_context` (`uint32_t`).
 * @param dw_options Numeric control flag, index, or state parameter `dw_options` (`uint32_t`).
 * @param sz_property Null-terminated ANSI string parameter `sz_property`.
 * @param sz_value Caller-allocated ANSI output buffer `sz_value` (or NULL when querying length).
 * @param pcch_value In/out or output pointer `pcch_value` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListGetInfoA(const char* sz_product, const char* sz_user_name, uint32_t dw_context, uint32_t dw_options, const char* sz_property, char* sz_value, uint32_t* pcch_value);

/**
 * @brief Queries properties of the source list.
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_user_name Null-terminated UTF-16LE string parameter `sz_user_name`.
 * @param dw_context Numeric control flag, index, or state parameter `dw_context` (`uint32_t`).
 * @param dw_options Numeric control flag, index, or state parameter `dw_options` (`uint32_t`).
 * @param sz_property Null-terminated UTF-16LE string parameter `sz_property`.
 * @param sz_value Caller-allocated UTF-16LE output buffer `sz_value` (or NULL when querying length).
 * @param pcch_value In/out or output pointer `pcch_value` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListGetInfoW(const uint16_t* sz_product, const uint16_t* sz_user_name, uint32_t dw_context, uint32_t dw_options, const uint16_t* sz_property, uint16_t* sz_value, uint32_t* pcch_value);

/**
 * @brief Sets info A.
 * @param szProductCodeOrPatchCode Null-terminated ANSI string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated ANSI string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param szProperty Null-terminated ANSI string parameter `szProperty`.
 * @param szValue Null-terminated ANSI string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListSetInfoA(const char* szProductCodeOrPatchCode, const char* szUserSid, uint32_t dwContext, uint32_t dwOptions, const char* szProperty, const char* szValue);

/**
 * @brief Sets info W.
 * @param szProductCodeOrPatchCode Null-terminated UTF-16LE string parameter `szProductCodeOrPatchCode`.
 * @param szUserSid Null-terminated UTF-16LE string parameter `szUserSid`.
 * @param dwContext Numeric control flag, index, or state parameter `dwContext` (`uint32_t`).
 * @param dwOptions Numeric control flag, index, or state parameter `dwOptions` (`uint32_t`).
 * @param szProperty Null-terminated UTF-16LE string parameter `szProperty`.
 * @param szValue Null-terminated UTF-16LE string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSourceListSetInfoW(const uint16_t* szProductCodeOrPatchCode, const uint16_t* szUserSid, uint32_t dwContext, uint32_t dwOptions, const uint16_t* szProperty, const uint16_t* szValue);

/**
 * @brief Gets a single property from the summary information stream (ANSI).
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @param uiProperty Numeric control flag, index, or state parameter `uiProperty` (`uint32_t`).
 * @param puiDataType In/out or output pointer `puiDataType` of type `uint32_t*`.
 * @param piValue In/out or output pointer `piValue` of type `int32_t*`.
 * @param pftValue Opaque window, automation, callback context, or transaction pointer `pftValue`.
 * @param szValueBuf Caller-allocated ANSI output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoGetPropertyA(MSIHANDLE hSummaryInfo, uint32_t uiProperty, uint32_t* puiDataType, int32_t* piValue, void* pftValue, char* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Returns the number of existing properties in the summary information stream.
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @param puiPropertyCount In/out or output pointer `puiPropertyCount` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoGetPropertyCount(MSIHANDLE hSummaryInfo, uint32_t* puiPropertyCount);

/**
 * @brief Gets a single property from the summary information stream (Unicode).
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @param uiProperty Numeric control flag, index, or state parameter `uiProperty` (`uint32_t`).
 * @param puiDataType In/out or output pointer `puiDataType` of type `uint32_t*`.
 * @param piValue In/out or output pointer `piValue` of type `int32_t*`.
 * @param pftValue Opaque window, automation, callback context, or transaction pointer `pftValue`.
 * @param szValueBuf Caller-allocated UTF-16LE output buffer `szValueBuf` (or NULL when querying length).
 * @param pcchValueBuf In/out or output pointer `pcchValueBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoGetPropertyW(MSIHANDLE hSummaryInfo, uint32_t uiProperty, uint32_t* puiDataType, int32_t* piValue, void* pftValue, uint16_t* szValueBuf, uint32_t* pcchValueBuf);

/**
 * @brief Writes the modified summary information stream back to the underlying database and/or `.msi` storage container on disk.
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoPersist(MSIHANDLE hSummaryInfo);

/**
 * @brief Sets a single property in the summary information stream (ANSI).
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @param uiProperty Numeric control flag, index, or state parameter `uiProperty` (`uint32_t`).
 * @param uiDataType Numeric control flag, index, or state parameter `uiDataType` (`uint32_t`).
 * @param iValue Numeric control flag, index, or state parameter `iValue` (`int32_t`).
 * @param pftValue Opaque window, automation, callback context, or transaction pointer `pftValue`.
 * @param szValue Null-terminated ANSI string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoSetPropertyA(MSIHANDLE hSummaryInfo, uint32_t uiProperty, uint32_t uiDataType, int32_t iValue, void* pftValue, const char* szValue);

/**
 * @brief Sets a single property in the summary information stream (Unicode).
 * @param hSummaryInfo Windows Installer handle `hSummaryInfo` referencing the target session, database, view, or record.
 * @param uiProperty Numeric control flag, index, or state parameter `uiProperty` (`uint32_t`).
 * @param uiDataType Numeric control flag, index, or state parameter `uiDataType` (`uint32_t`).
 * @param iValue Numeric control flag, index, or state parameter `iValue` (`int32_t`).
 * @param pftValue Opaque window, automation, callback context, or transaction pointer `pftValue`.
 * @param szValue Null-terminated UTF-16LE string parameter `szValue`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiSummaryInfoSetPropertyW(MSIHANDLE hSummaryInfo, uint32_t uiProperty, uint32_t uiDataType, int32_t iValue, void* pftValue, const uint16_t* szValue);

/**
 * @brief Increments the usage metric for a feature and returns the installation state (ANSI).
 * @param sz_product Null-terminated ANSI string parameter `sz_product`.
 * @param sz_feature Null-terminated ANSI string parameter `sz_feature`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiUseFeatureA(const char* sz_product, const char* sz_feature);

/**
 * @brief Increments the usage count for a particular feature and returns the installation state (ANSI).
 * @param szProduct Null-terminated ANSI string parameter `szProduct`.
 * @param szFeature Null-terminated ANSI string parameter `szFeature`.
 * @param dwInstallMode Numeric control flag, index, or state parameter `dwInstallMode` (`uint32_t`).
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiUseFeatureExA(const char* szProduct, const char* szFeature, uint32_t dwInstallMode, uint32_t dwReserved);

/**
 * @brief Increments the usage count for a particular feature and returns the installation state.
 * @param szProduct Null-terminated UTF-16LE string parameter `szProduct`.
 * @param szFeature Null-terminated UTF-16LE string parameter `szFeature`.
 * @param dwInstallMode Numeric control flag, index, or state parameter `dwInstallMode` (`uint32_t`).
 * @param dwReserved Numeric control flag, index, or state parameter `dwReserved` (`uint32_t`).
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiUseFeatureExW(const uint16_t* szProduct, const uint16_t* szFeature, uint32_t dwInstallMode, uint32_t dwReserved);

/**
 * @brief Increments the usage metric for a feature and returns the installation state (Unicode).
 * @param sz_product Null-terminated UTF-16LE string parameter `sz_product`.
 * @param sz_feature Null-terminated UTF-16LE string parameter `sz_feature`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiUseFeatureW(const uint16_t* sz_product, const uint16_t* sz_feature);

/**
 * @brief Verifies sufficient disk space. This is an unimplemented stub.
 * @param hInstall Windows Installer handle `hInstall` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiVerifyDiskSpace(MSIHANDLE hInstall);

/**
 * @brief Validates a package against the original install package (ANSI).
 * @param szPackagePath Null-terminated ANSI string parameter `szPackagePath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiVerifyPackageA(const char* szPackagePath);

/**
 * @brief Validates a package against the original install package (Unicode).
 * @param szPackagePath Null-terminated UTF-16LE string parameter `szPackagePath`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiVerifyPackageW(const uint16_t* szPackagePath);

/**
 * @brief Releases the result set for an executed view so it can be re-executed.
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiViewClose(MSIHANDLE hView);

/**
 * @brief Executes a SQL view query against its associated database.
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiViewExecute(MSIHANDLE hView, MSIHANDLE hRecord);

/**
 * @brief Fetches the next sequential record from an executed view.
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param phRecord Output pointer receiving the allocated or resolved `phRecord` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiViewFetch(MSIHANDLE hView, MSIHANDLE* phRecord);

/**
 * @brief Returns a record containing column names (`MSICOLINFO_NAMES = 0`) or definitions (`MSICOLINFO_TYPES = 1`).
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param eColumnInfo Numeric control flag, index, or state parameter `eColumnInfo` (`uint32_t`).
 * @param phRecord Output pointer receiving the allocated or resolved `phRecord` Windows Installer handle.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiViewGetColumnInfo(MSIHANDLE hView, uint32_t eColumnInfo, MSIHANDLE* phRecord);

/**
 * @brief Validates a view execution and returns any error that occurred (ANSI).
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param szColumnNameBuffer Caller-allocated ANSI output buffer `szColumnNameBuffer` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiViewGetErrorA(MSIHANDLE hView, char* szColumnNameBuffer, uint32_t* pcchBuf);

/**
 * @brief Validates a view execution and returns any error that occurred.
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param szColumnNameBuffer Caller-allocated UTF-16LE output buffer `szColumnNameBuffer` (or NULL when querying length).
 * @param pcchBuf In/out or output pointer `pcchBuf` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `int32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
int32_t MSI_WINAPI MsiViewGetErrorW(MSIHANDLE hView, uint16_t* szColumnNameBuffer, uint32_t* pcchBuf);

/**
 * @brief Modifies a view using a record and an `MSIMODIFY_*` mode.
 * @param hView Windows Installer handle `hView` referencing the target session, database, view, or record.
 * @param eModifyMode Numeric control flag, index, or state parameter `eModifyMode` (`int32_t`).
 * @param hRecord Windows Installer handle `hRecord` referencing the target session, database, view, or record.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI MsiViewModify(MSIHANDLE hView, int32_t eModifyMode, MSIHANDLE hRecord);

/**
 * @brief Queries the instance count of a multi-instance package. This is an unimplemented stub.
 * @param szProductCode Null-terminated UTF-16LE string parameter `szProductCode`.
 * @param pdwInstanceCount In/out or output pointer `pdwInstanceCount` of type `uint32_t*`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t MSI_WINAPI QueryInstanceCount(const uint16_t* szProductCode, uint32_t* pdwInstanceCount);

/**
 * @brief Internal Wine export for executing DLL custom actions out-of-process via RPC.
 * @param client_pid Numeric control flag, index, or state parameter `client_pid` (`uint32_t`).
 * @param guid Pointer to the 128-bit COM interface or class identifier `guid`.
 * @return Win32 status code, state enum, or `uint32_t` value (`0` == `ERROR_SUCCESS` where applicable).
 */
uint32_t __wine_msi_call_dll_function(uint32_t client_pid, const MSI_GUID* guid);

#ifdef __cplusplus
}
#endif

#endif /* MSI_RS_WIN32_COMPAT_H */
