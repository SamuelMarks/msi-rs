"""Type stubs for the msi-rs Python package."""

from __future__ import annotations

import os
from enum import IntEnum
from pathlib import Path
from types import ModuleType, TracebackType
from typing import (
    Callable,
    Dict,
    List,
    Mapping,
    MutableMapping,
    Optional,
    Sequence,
    Tuple,
    Type,
    TypedDict,
    Union,
)

TableFieldValue = Union[None, int, str, bytes]
TableRow = Dict[str, TableFieldValue]

class MsiError(Exception):
    """Base exception for all msi-rs errors."""

class ValidationError(MsiError):
    """Raised when MSI or WiX schema/identifier validation fails."""

class DatabaseError(MsiError):
    """Raised when MSI relational database or CFB operations fail."""

class CabinetError(MsiError):
    """Raised when Cabinet (.cab) compression or extraction fails."""

class IoError(MsiError):
    """Raised when filesystem or stream I/O operations fail."""

class WixError(MsiError):
    """Raised when WiX preprocessing, XML parsing, compiling, or linking fails."""

class CompressionType(IntEnum):
    """Cabinet compression algorithm types."""

    NONE = 0
    MSZIP = 1
    QUANTUM = 2
    LZX = 3

class ProductVersion:
    """Strongly-typed Windows Installer semantic version (major.minor.build)."""

    major: int
    minor: int
    build: int

    def __init__(self, major: int, minor: int, build: int = 0) -> None:
        """Initializes a ProductVersion.

        Args:
            major: Major version component (0..=255).
            minor: Minor version component (0..=255).
            build: Build version component (0..=65535).
        """

    @staticmethod
    def parse(version_str: str) -> ProductVersion:
        """Parses a dotted version string into a ProductVersion.

        Args:
            version_str: Version string such as '1.2.3'.

        Returns:
            Parsed ProductVersion instance.
        """

    def as_tuple(self) -> Tuple[int, int, int]:
        """Returns version components as a (major, minor, build) tuple.

        Returns:
            Three-element (major, minor, build) integer tuple.
        """

    def __lt__(self, other: ProductVersion) -> bool:
        """Returns True if self < other.

        Args:
            other: Version to compare against.

        Returns:
            True when self precedes other in version order.
        """

    def __le__(self, other: ProductVersion) -> bool:
        """Returns True if self <= other.

        Args:
            other: Version to compare against.

        Returns:
            True when self is less than or equal to other.
        """

    def __eq__(self, other: object) -> bool:
        """Returns True if self == other.

        Args:
            other: Object to compare against.

        Returns:
            True when other is a ProductVersion with identical components.
        """

    def __ne__(self, other: object) -> bool:
        """Returns True if self != other.

        Args:
            other: Object to compare against.

        Returns:
            True when other differs from self.
        """

    def __gt__(self, other: ProductVersion) -> bool:
        """Returns True if self > other.

        Args:
            other: Version to compare against.

        Returns:
            True when self follows other in version order.
        """

    def __ge__(self, other: ProductVersion) -> bool:
        """Returns True if self >= other.

        Args:
            other: Version to compare against.

        Returns:
            True when self is greater than or equal to other.
        """

class Package:
    """Loaded Windows Installer (.msi) package."""

    @staticmethod
    def open(path: Union[str, os.PathLike[str]]) -> Package:
        """Opens an existing .msi package from disk.

        Args:
            path: Path to the .msi file.

        Returns:
            Loaded Package instance.
        """

    @staticmethod
    def from_bytes(bytes: bytes) -> Package:
        """Parses an .msi package from an in-memory byte buffer.

        Args:
            bytes: Raw Compound File Binary bytes.

        Returns:
            Parsed Package instance.
        """

    def save(self, path: Union[str, os.PathLike[str]]) -> None:
        """Writes the package to a filesystem path.

        Args:
            path: Destination file path.
        """

    def to_bytes(self) -> bytes:
        """Serializes the package into raw Compound File Binary bytes.

        Returns:
            Serialized CFB container bytes.
        """

    def get_property(self, name: str) -> Optional[str]:
        """Looks up a value in the Property table.

        Args:
            name: Property identifier.

        Returns:
            Property string value if present, otherwise None.
        """

    @property
    def properties(self) -> Dict[str, str]:
        """Returns all Property table key-value pairs.

        Returns:
            Dictionary mapping property names to string values.
        """

    @property
    def table_names(self) -> List[str]:
        """Returns the names of all tables in the database.

        Returns:
            Sorted list of database table names.
        """

    @property
    def architecture(self) -> str:
        """Returns the target processor architecture identifier.

        Returns:
            Architecture identifier string (e.g. 'x64', 'x86', 'arm64').
        """

    @property
    def template(self) -> Optional[str]:
        """Returns the Summary Information Template string if set.

        Returns:
            Summary Information Template string or None.
        """

    def get_table(self, name: str) -> List[TableRow]:
        """Returns all rows of a database table as dictionaries.

        Args:
            name: Table name to query.

        Returns:
            List of row dictionaries mapping column names to typed field values.
        """

    def extract_cabinet(
        self, cabinet_name: str, destination_dir: Union[str, os.PathLike[str]]
    ) -> List[str]:
        """Extracts an embedded cabinet stream to a directory on disk.

        Args:
            cabinet_name: Embedded cabinet stream name (e.g. 'cab1.cab').
            destination_dir: Target output directory.

        Returns:
            List of extracted destination file paths.
        """

    def __enter__(self) -> Package:
        """Enters context manager scope returning self.

        Returns:
            This Package instance.
        """

    def __exit__(
        self,
        exc_type: Optional[Type[BaseException]] = None,
        exc_val: Optional[BaseException] = None,
        exc_tb: Optional[TracebackType] = None,
    ) -> bool:
        """Exits context manager scope.

        Args:
            exc_type: Exception class if raised.
            exc_val: Exception instance if raised.
            exc_tb: Traceback if raised.

        Returns:
            False so raised exceptions are never suppressed.
        """

class PackageBuilder:
    """Incremental builder for authoring Windows Installer (.msi) packages."""

    def __init__(
        self,
        product_name: str,
        manufacturer: str,
        version: Union[str, Tuple[int, ...], ProductVersion],
        product_code: Optional[str] = None,
        upgrade_code: Optional[str] = None,
    ) -> None:
        """Creates a new PackageBuilder.

        Args:
            product_name: User-facing product name.
            manufacturer: Vendor/manufacturer name.
            version: Product version string, tuple, or ProductVersion.
            product_code: Optional ProductCode GUID.
            upgrade_code: Optional UpgradeCode GUID.
        """

    def set_product_name(self, name: str) -> None:
        """Sets the ProductName property.

        Args:
            name: Product name string.
        """

    def set_manufacturer(self, mfr: str) -> None:
        """Sets the Manufacturer property.

        Args:
            mfr: Manufacturer string.
        """

    def set_version(self, version: Union[str, Tuple[int, ...], ProductVersion]) -> None:
        """Sets the ProductVersion property.

        Args:
            version: Version string, tuple, or ProductVersion.
        """

    def set_compression(self, compression: int) -> None:
        """Sets the cabinet compression algorithm code.

        Args:
            compression: CompressionType integer constant.
        """

    def set_product_code(self, code: str) -> None:
        """Sets the ProductCode GUID.

        Args:
            code: Braced GUID string.
        """

    def set_upgrade_code(self, code: str) -> None:
        """Sets the UpgradeCode GUID.

        Args:
            code: Braced GUID string.
        """

    def set_architecture(self, arch: str) -> None:
        """Sets the target CPU architecture.

        Args:
            arch: Architecture string ('x86', 'x64', 'arm64', etc.).
        """

    def set_platform(self, arch: str) -> None:
        """Alias for set_architecture.

        Args:
            arch: Architecture string ('x86', 'x64', 'arm64', etc.).
        """

    def set_installer_version(self, version: int) -> None:
        """Sets the minimum Windows Installer schema version (e.g. 200, 500).

        Args:
            version: Installer schema integer version.
        """

    def add_property(self, name: str, value: str) -> None:
        """Inserts or updates a Property table entry.

        Args:
            name: Property identifier.
            value: Property string value.
        """

    def add_directory(
        self,
        dir_id: str,
        parent_id: Optional[str] = None,
        default_dir: str = ".",
    ) -> None:
        """Adds a row to the Directory table.

        Args:
            dir_id: Directory primary key identifier.
            parent_id: Optional parent directory identifier.
            default_dir: DefaultDir short|long folder name specification.
        """

    def add_component(
        self,
        comp_id: str,
        dir_id: str,
        comp_guid: Optional[str] = None,
        attributes: Optional[int] = None,
        condition: Optional[str] = None,
        keypath: Optional[str] = None,
    ) -> None:
        """Adds a row to the Component table.

        Args:
            comp_id: Component identifier.
            dir_id: Target Directory identifier.
            comp_guid: Optional ComponentId GUID.
            attributes: Optional component bitmask attributes.
            condition: Optional conditional expression.
            keypath: Optional KeyPath file/registry identifier.
        """

    def add_feature(
        self,
        feat_id: str,
        parent_id: Optional[str] = None,
        title: Optional[str] = None,
        description: Optional[str] = None,
        display: Optional[int] = None,
        level: Optional[int] = None,
        dir_id: Optional[str] = None,
        attributes: Optional[int] = None,
    ) -> None:
        """Adds a row to the Feature table.

        Args:
            feat_id: Feature identifier.
            parent_id: Optional parent feature identifier.
            title: Optional display title.
            description: Optional feature description.
            display: Optional UI display order.
            level: Optional install level.
            dir_id: Optional configurable directory identifier.
            attributes: Optional feature attributes bitmask.
        """

    def add_feature_component(self, feat_id: str, comp_id: str) -> None:
        """Associates a Component with a Feature in FeatureComponents.

        Args:
            feat_id: Feature identifier.
            comp_id: Component identifier.
        """

    def add_file(
        self,
        file_id: str,
        comp_id: str,
        file_name: str,
        file_size: int,
        version: Optional[str] = None,
        language: Optional[str] = None,
        attributes: Optional[int] = None,
        sequence: Optional[int] = None,
    ) -> None:
        """Adds a row to the File table.

        Args:
            file_id: File primary key identifier.
            comp_id: Owning Component identifier.
            file_name: Short|Long file name string.
            file_size: File size in bytes.
            version: Optional file version string.
            language: Optional language LCID string.
            attributes: Optional file attributes bitmask.
            sequence: Optional media sequence number.
        """

    def add_media(
        self,
        disk_id: int,
        last_sequence: int,
        disk_prompt: Optional[str] = None,
        cabinet: Optional[str] = None,
        volume_label: Optional[str] = None,
        source: Optional[str] = None,
    ) -> None:
        """Adds a row to the Media table.

        Args:
            disk_id: Media DiskId primary key.
            last_sequence: Highest file sequence number in this media.
            disk_prompt: Optional disk prompt text.
            cabinet: Optional cabinet name (prefixed with '#' when embedded).
            volume_label: Optional volume label string.
            source: Optional property name for source location.
        """

    def add_embedded_cabinet(self, name: str, data: bytes) -> None:
        """Embeds raw cabinet archive bytes into the package.

        Args:
            name: Cabinet stream name.
            data: Raw .cab archive bytes.
        """

    def add_file_from_disk(
        self,
        source_path: Union[str, os.PathLike[str]],
        target_dir_id: str,
        feature_id: str,
        component_id: Optional[str] = None,
        file_id: Optional[str] = None,
    ) -> str:
        """Stages a file from disk into a cabinet-backed component and feature.

        Args:
            source_path: Path to source file on disk.
            target_dir_id: Target Directory identifier.
            feature_id: Feature identifier to link component to.
            component_id: Optional explicit Component identifier.
            file_id: Optional explicit File identifier.

        Returns:
            Generated or explicit File table primary key.
        """

    def build(self) -> Package:
        """Finalizes and builds an in-memory Package.

        Returns:
            Constructed Package instance.
        """

    def build_to_file(self, path: Union[str, os.PathLike[str]]) -> None:
        """Builds and writes the .msi package directly to disk.

        Args:
            path: Destination .msi path.
        """

    def build_to_bytes(self) -> bytes:
        """Builds and serializes the .msi package into bytes.

        Returns:
            Serialized .msi CFB archive bytes.
        """

    def __enter__(self) -> PackageBuilder:
        """Enters context manager scope returning self.

        Returns:
            This PackageBuilder instance.
        """

    def __exit__(
        self,
        exc_type: Optional[Type[BaseException]] = None,
        exc_val: Optional[BaseException] = None,
        exc_tb: Optional[TracebackType] = None,
    ) -> bool:
        """Exits context manager scope.

        Args:
            exc_type: Exception class if raised.
            exc_val: Exception instance if raised.
            exc_tb: Traceback if raised.

        Returns:
            False so raised exceptions are never suppressed.
        """

def sanitize_identifier(name: str) -> str:
    """Sanitizes an arbitrary string into a valid Windows Installer identifier.

    Args:
        name: Raw identifier candidate string.

    Returns:
        Valid MSI Identifier string (1..=72 ASCII identifier characters).
    """

def build_msi(
    source_dir: Union[str, os.PathLike[str]],
    output_path: Union[str, os.PathLike[str]],
    *,
    product_name: str,
    version: Union[str, Tuple[int, ...], ProductVersion],
    manufacturer: str,
    product_code: Optional[str] = None,
    upgrade_code: Optional[str] = None,
    install_dir_name: Optional[str] = None,
    arch: Optional[str] = None,
    compression: CompressionType = CompressionType.MSZIP,
    progress_callback: Optional[Callable[[str, int, int], None]] = None,
) -> None:
    """Builds an installable .msi package directly from a directory of files.

    Args:
        source_dir: Local filesystem directory containing payload files.
        output_path: Target filesystem path where the .msi package will be saved.
        product_name: User-facing product name string.
        version: Version string, tuple, or ProductVersion.
        manufacturer: Vendor or author name string.
        product_code: Optional ProductCode GUID.
        upgrade_code: Optional UpgradeCode GUID.
        install_dir_name: Optional directory name under ProgramFiles.
        arch: Optional target processor architecture.
        compression: Cabinet compression type.
        progress_callback: Optional progress callback receiving (phase, current, total).
    """

def compile_wix(
    source: Union[str, os.PathLike[str]],
    output_path: Union[str, os.PathLike[str]],
    *,
    variables: Optional[Dict[str, str]] = None,
    arch: Optional[str] = None,
) -> None:
    """Compiles WiX XML source (.wxs) into an installable .msi package.

    Args:
        source: Path to a .wxs file on disk, or raw WiX XML string.
        output_path: Destination path for the .msi package.
        variables: Optional preprocessor variable bindings.
        arch: Optional target processor architecture.
    """

class MsiInspectionReport(TypedDict):
    """Structured inspection report returned by inspect_msi."""

    metadata: Dict[str, str]
    tables: Dict[str, List[TableRow]]
    table_names: List[str]

def inspect_msi(msi_path: Union[str, os.PathLike[str]]) -> MsiInspectionReport:
    """Inspects a Windows Installer (.msi) package and returns its relational contents.

    Args:
        msi_path: Filesystem path to the .msi package.

    Returns:
        Structured MsiInspectionReport containing metadata, tables, and table_names.
    """

def _try_load_extension_file(
    binary_path: Path,
    modules: MutableMapping[str, ModuleType],
) -> Optional[ModuleType]:
    """Attempts to load a single native `_msi` shared library file.

    Args:
        binary_path: Candidate shared library path.
        modules: Module registry mapping.

    Returns:
        Loaded extension ModuleType on success, or None if unusable.
    """

def _load_native_extension(
    pkg_dir: Optional[Path] = None,
    env: Optional[Mapping[str, str]] = None,
    search_path: Optional[Sequence[str]] = None,
    modules: Optional[MutableMapping[str, ModuleType]] = None,
) -> ModuleType:
    """Resolves and loads the compiled `msi-rs` native `_msi` extension module.

    Args:
        pkg_dir: Optional package directory override.
        env: Optional environment variable mapping override.
        search_path: Optional search path override.
        modules: Optional module registry override.

    Returns:
        Loaded `msi-rs` native `_msi` extension module.
    """
