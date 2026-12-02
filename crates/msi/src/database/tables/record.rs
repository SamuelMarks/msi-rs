//! Generic table record representation and binary serialization / deserialization.
//!
//! Conforms directly to the Windows Installer SDK physical table stream layout.

use crate::database::column::{ColumnDef, DataType};
use crate::database::physical::PhysicalTableLayout;
use crate::database::string_pool::StringPool;
use crate::database::tables::types::StringPoolId;
use crate::error::{IntegrityContext, MsiError, Result};
use std::fmt;

/// Sentinels representing `NULL` integers in Windows Installer SDK (`MsiRecordGetInteger`).
pub const MSI_NULL_INTEGER_16: i16 = i16::MIN;

/// 32-bit Sentinel representing `NULL` integer (`0x80000000` / `-2147483648`).
pub const MSI_NULL_INTEGER_32: i32 = i32::MIN;

/// Mask used to serialize and deserialize MSI short integers.
///
/// According to the Windows Installer specification, valid short integers (16-bit)
/// are transformed by applying an XOR mask of `0x8000`. The physical value `0x0000`
/// is reserved explicitly to represent a `NULL` short integer, meaning the valid
/// physical range for values shifts. This avoids collisions with the `NULL` sentinel.
pub const MSI_SHORT_INT_MASK: u16 = 0x8000;

/// Mask used to serialize and deserialize MSI long integers.
///
/// According to the Windows Installer specification, valid long integers (32-bit)
/// are transformed by applying an XOR mask of `0x8000_0000`.
pub const MSI_LONG_INT_MASK: u32 = 0x8000_0000;

/// Physical value representing a `NULL` long integer.
pub const MSI_LONG_NULL_RAW: u32 = 0x0000_0000;

/// Strongly-typed field value in an MSI database table record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum FieldValue {
    /// 16-bit integer (i2 / I2).
    Short(i16),
    /// 32-bit integer (i4 / I4).
    Long(i32),
    /// String value (s / S / l / L).
    String(String),
    /// Stream identifier (v / V).
    Stream(StringPoolId),
    /// Null field value.
    #[default]
    Null,
}

impl FieldValue {
    /// Returns whether this field is [`FieldValue::Null`].
    ///
    /// # Returns
    ///
    /// `true` if null, `false` otherwise.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

impl fmt::Display for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Short(v) => write!(f, "{v}"),
            Self::Long(v) => write!(f, "{v}"),
            Self::String(s) => write!(f, "{s}"),
            Self::Stream(id) => write!(f, "{id}"),
            Self::Null => write!(f, "NULL"),
        }
    }
}

/// Generic record containing an ordered list of fields corresponding to a table's columns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    /// Ordered vector of field values in this record.
    fields: Vec<FieldValue>,
    /// Optional binary stream buffers and read cursors indexed by field index.
    streams: std::collections::BTreeMap<usize, (Vec<u8>, usize)>,
}

impl Record {
    /// Creates a new empty [`Record`].
    ///
    /// # Returns
    ///
    /// An empty [`Record`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            fields: Vec::new(),
            streams: std::collections::BTreeMap::new(),
        }
    }

    /// Creates a [`Record`] with the specified fields.
    ///
    /// # Arguments
    ///
    /// * `fields` - Vector of [`FieldValue`].
    ///
    /// # Returns
    ///
    /// A new [`Record`].
    #[must_use]
    pub const fn with_fields(fields: Vec<FieldValue>) -> Self {
        Self {
            fields,
            streams: std::collections::BTreeMap::new(),
        }
    }

    /// Stores a binary stream buffer at the given 0-based field index and resets its read cursor to `0`.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    /// * `data` - Binary stream payload bytes.
    pub fn set_stream_bytes(&mut self, idx: usize, data: Vec<u8>) {
        if idx < self.fields.len() {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "Bounded binary format or domain value fits within target integer width"
            )]
            let id = StringPoolId::new((idx as u32).saturating_add(1));
            crate::error::slice_set(self.fields.as_mut(), idx, FieldValue::Stream(id));
            self.streams.insert(idx, (data, 0));
        }
    }

    /// Resets the read cursor of the binary stream at the given 0-based field index to `0`.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// `true` if the field holds a binary stream and its cursor was reset, `false` otherwise.
    pub fn reset_stream_cursor(&mut self, idx: usize) -> bool {
        if let Some((_, cursor)) = self.streams.get_mut(&idx) {
            *cursor = 0;
            true
        } else {
            false
        }
    }

    /// Returns the total byte length of the binary stream stored at the given 0-based field index.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional total stream length in bytes.
    #[must_use]
    pub fn stream_len(&self, idx: usize) -> Option<usize> {
        self.streams.get(&idx).map(|(bytes, _)| bytes.len())
    }

    /// Returns a slice of the binary stream bytes stored at the given 0-based field index.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional byte slice of the stored stream payload.
    #[must_use]
    pub fn get_stream_bytes(&self, idx: usize) -> Option<&[u8]> {
        self.streams.get(&idx).map(|(bytes, _)| bytes.as_slice())
    }

    /// Returns the remaining unread byte count of the binary stream at the given 0-based field index.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional remaining byte count from the current read cursor to the end of the stream.
    #[must_use]
    pub fn stream_remaining(&self, idx: usize) -> Option<usize> {
        self.streams
            .get(&idx)
            .map(|(bytes, cursor)| bytes.len().saturating_sub(*cursor))
    }

    /// Reads up to `max_bytes` from the binary stream at the given 0-based field index and advances the cursor.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    /// * `out` - Destination slice to receive stream bytes.
    ///
    /// # Returns
    ///
    /// Optional number of bytes copied into `out`.
    pub fn read_stream_bytes(&mut self, idx: usize, out: &mut [u8]) -> Option<usize> {
        let (bytes, cursor) = self.streams.get_mut(&idx)?;
        let available = bytes.len().saturating_sub(*cursor);
        let to_read = available.min(out.len());
        crate::error::slice_copy(
            &mut *out,
            ..to_read,
            bytes
                .get(*cursor..(*cursor).saturating_add(to_read))
                .unwrap_or_default(),
        );
        *cursor = (*cursor).saturating_add(to_read);
        Some(to_read)
    }

    /// Clears all fields in the record to [`FieldValue::Null`] and removes any attached stream buffers.
    pub fn clear_data(&mut self) {
        self.fields.fill(FieldValue::Null);
        self.streams.clear();
    }

    /// Adds a field to the record.
    ///
    /// # Arguments
    ///
    /// * `field` - Field value to append.
    pub fn push(&mut self, field: FieldValue) {
        self.fields.push(field);
    }

    /// Returns a slice of the fields in this record.
    ///
    /// # Returns
    ///
    /// Slice of [`FieldValue`].
    #[must_use]
    pub fn fields(&self) -> &[FieldValue] {
        &self.fields
    }

    /// Returns the string slice at `idx` if that field is [`FieldValue::String`].
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional borrowed string slice.
    #[must_use]
    pub fn get_str(&self, idx: usize) -> Option<&str> {
        match self.fields.get(idx) {
            Some(FieldValue::String(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the 16-bit integer at `idx` if that field is [`FieldValue::Short`].
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional 16-bit integer.
    #[must_use]
    pub fn get_i16(&self, idx: usize) -> Option<i16> {
        match self.fields.get(idx) {
            Some(&FieldValue::Short(v)) => Some(v),
            _ => None,
        }
    }

    /// Returns the 32-bit integer at `idx` if that field is [`FieldValue::Long`] or [`FieldValue::Short`].
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    ///
    /// # Returns
    ///
    /// Optional widened 32-bit integer.
    #[must_use]
    pub fn get_i32(&self, idx: usize) -> Option<i32> {
        match self.fields.get(idx) {
            Some(&FieldValue::Long(v)) => Some(v),
            Some(&FieldValue::Short(v)) => Some(i32::from(v)),
            _ => None,
        }
    }

    /// Returns a mutable slice of the fields in this record.
    ///
    /// # Returns
    ///
    /// Mutable slice of [`FieldValue`].
    #[must_use]
    pub fn fields_mut(&mut self) -> &mut [FieldValue] {
        &mut self.fields
    }

    /// Appends a new field to the record.
    ///
    /// # Arguments
    ///
    /// * `field` - The [`FieldValue`] to append.
    pub fn push_field(&mut self, field: FieldValue) {
        self.fields.push(field);
    }

    /// Reads a 2-byte or 3-byte little-endian string-pool index from `bytes` at `*cursor`.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Serialized record row bytes.
    /// * `cursor` - Mutable byte offset incremented by `string_index_size`.
    /// * `string_index_size` - Pool reference byte width (`2` or `3`).
    ///
    /// # Returns
    ///
    /// Decoded 1-based string pool identifier (`0` for `NULL`).
    fn read_pool_id_at(bytes: &[u8], cursor: &mut usize, string_index_size: usize) -> u32 {
        if string_index_size == 3 {
            let id = u32::from_le_bytes([
                bytes.get(*cursor).copied().unwrap_or_default(),
                bytes
                    .get(cursor.saturating_add(1))
                    .copied()
                    .unwrap_or_default(),
                bytes
                    .get(cursor.saturating_add(2))
                    .copied()
                    .unwrap_or_default(),
                0,
            ]);
            *cursor = cursor.saturating_add(3);
            id
        } else {
            let id = u32::from(crate::error::read_u16_le(bytes, *cursor));
            *cursor = cursor.saturating_add(2);
            id
        }
    }

    /// Deserializes a single field from binary format.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw little-endian column bytes from the table stream.
    /// * `col` - Schema [`ColumnDef`] describing the field's data type.
    /// * `pool` - Database [`StringPool`] used to resolve string pool indices.
    /// * `string_index_size` - Byte width (`2` or `3`) of string pool references.
    ///
    /// # Returns
    ///
    /// Decoded [`FieldValue`] corresponding to `col`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DataIntegrity`] if `col` is a string column whose non-zero string pool index cannot be resolved in `pool`.
    pub fn deserialize_field(
        bytes: &[u8],
        col: &ColumnDef,
        pool: &StringPool,
        string_index_size: usize,
    ) -> Result<FieldValue> {
        match col.data_type {
            DataType::Short => {
                let raw = crate::error::read_u16_le(bytes, 0);
                if raw == 0x0000 {
                    Ok(FieldValue::Null)
                } else {
                    #[allow(
                        clippy::cast_possible_wrap,
                        reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
                    )]
                    Ok(FieldValue::Short((raw ^ MSI_SHORT_INT_MASK) as i16))
                }
            }
            DataType::Long => {
                let raw = crate::error::read_u32_le(bytes, 0);
                if raw == MSI_LONG_NULL_RAW {
                    Ok(FieldValue::Null)
                } else {
                    #[allow(
                        clippy::cast_possible_wrap,
                        reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
                    )]
                    Ok(FieldValue::Long((raw ^ MSI_LONG_INT_MASK) as i32))
                }
            }
            DataType::Stream => {
                let raw = crate::error::read_u16_le(bytes, 0);
                if raw == 0 {
                    Ok(FieldValue::Null)
                } else {
                    Ok(FieldValue::Stream(StringPoolId::new(u32::from(raw))))
                }
            }
            DataType::String { .. } => {
                let raw = if string_index_size == 2 {
                    u32::from(crate::error::read_u16_le(bytes, 0))
                } else {
                    u32::from_le_bytes([
                        bytes.first().copied().unwrap_or_default(),
                        bytes.get(1).copied().unwrap_or_default(),
                        bytes.get(2).copied().unwrap_or_default(),
                        0,
                    ])
                };
                if raw == 0 {
                    Ok(FieldValue::Null)
                } else {
                    let s = pool.get_string(raw).map_err(|_| MsiError::DataIntegrity {
                        context: IntegrityContext::RecordDeserialization,
                        reason: format!("invalid string pool reference: {raw}"),
                    })?;
                    Ok(FieldValue::String(s.to_string()))
                }
            }
        }
    }

    /// Retrieves a field value by 0-based index.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based index.
    ///
    /// # Returns
    ///
    /// Optional reference to [`FieldValue`].
    #[must_use]
    pub fn get(&self, idx: usize) -> Option<&FieldValue> {
        self.fields.get(idx)
    }

    /// Sets the value of a field at the given 0-based index.
    ///
    /// # Arguments
    ///
    /// * `idx` - 0-based field index.
    /// * `val` - New [`FieldValue`].
    pub fn set(&mut self, idx: usize, val: FieldValue) {
        if idx < self.fields.len() {
            if !matches!(val, FieldValue::Stream(_)) {
                self.streams.remove(&idx);
            }
            crate::error::slice_set(self.fields.as_mut(), idx, val);
        }
    }

    /// Returns the number of fields in this record.
    ///
    /// # Returns
    ///
    /// Count of fields.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Returns whether this record has no fields.
    ///
    /// # Returns
    ///
    /// `true` if empty, `false` otherwise.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Validates this record against a slice of column definitions.
    ///
    /// Checks:
    /// - Field count matches column count.
    /// - Non-nullable columns do not contain [`FieldValue::Null`].
    /// - String values do not exceed maximum defined length.
    /// - Field types match column data types.
    ///
    /// # Arguments
    ///
    /// * `table_name` - Name of table for error reporting.
    /// * `columns` - Column definitions slice.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RecordLengthMismatch`] or [`MsiError::Validation`] on violation.
    ///
    /// # Returns
    ///
    /// `Ok(())` if all fields conform to `columns`.
    pub fn validate(&self, table_name: &str, columns: &[ColumnDef]) -> Result<()> {
        if self.fields.len() != columns.len() {
            return Err(MsiError::RecordLengthMismatch {
                expected: columns.len(),
                actual: self.fields.len(),
            });
        }

        for (i, (field, col)) in self.fields.iter().zip(columns.iter()).enumerate() {
            if !col.nullable && field.is_null() {
                return Err(MsiError::Validation {
                    element: format!("{table_name}.{}", col.name),
                    reason: format!("column {} is not nullable, but field {i} is NULL", col.name),
                });
            }

            match (field, col.data_type) {
                (FieldValue::Short(_), DataType::Short)
                | (FieldValue::Long(_), DataType::Long)
                | (FieldValue::Stream(_) | FieldValue::String(_), DataType::Stream)
                | (FieldValue::Null, _) => {}
                (FieldValue::String(ref s), DataType::String { max_len }) => {
                    if max_len > 0 && s.len() > usize::from(max_len) {
                        return Err(MsiError::Validation {
                            element: format!("{table_name}.{}", col.name),
                            reason: format!(
                                "string length {} exceeds maximum allowed length of {} for column {}",
                                s.len(),
                                max_len,
                                col.name
                            ),
                        });
                    }
                }
                _ => {
                    return Err(MsiError::Validation {
                        element: format!("{table_name}.{}", col.name),
                        reason: format!(
                            "field type mismatch for column {}: expected {:?}, got {:?}",
                            col.name, col.data_type, field
                        ),
                    });
                }
            }
        }

        Ok(())
    }

    /// Serializes this record into raw binary bytes using a string pool.
    ///
    /// # Arguments
    ///
    /// * `layout` - Physical table layout for field ordering.
    /// * `pool` - String pool used to intern strings and obtain 1-based indices.
    /// * `string_index_size` - Size of string pool index (2 or 3 bytes).
    ///
    /// # Returns
    ///
    /// Serialized byte vector for this record row.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RecordLengthMismatch`] if field count does not match column count.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Bounded binary format or domain value fits within target integer width"
    )]
    #[allow(
        clippy::cast_sign_loss,
        reason = "Bitwise representation or verified non-negative value intentionally reinterpreted as unsigned"
    )]
    pub fn serialize(
        &self,
        layout: &PhysicalTableLayout<'_>,
        pool: &mut StringPool,
        string_index_size: usize,
    ) -> Result<Vec<u8>> {
        let columns = layout.columns();
        if self.fields.len() != columns.len() {
            return Err(MsiError::RecordLengthMismatch {
                expected: columns.len(),
                actual: self.fields.len(),
            });
        }

        let mut out = Vec::new();

        // 1.1 Sequential Column Stream Ordering
        for (i, col) in columns.iter().enumerate() {
            let field = crate::error::slice_get(&self.fields, i)?;

            match col.data_type {
                DataType::Short => {
                    let val = match field {
                        FieldValue::Short(s) => (*s as u16) ^ MSI_SHORT_INT_MASK,
                        FieldValue::Null => 0x0000,
                        FieldValue::Long(l) => {
                            if *l > i32::from(i16::MAX) || *l < i32::from(i16::MIN) {
                                return Err(MsiError::DataIntegrity {
                                    context: IntegrityContext::RecordSerialization,
                                    reason: "integer exceeds bounds for short".into(),
                                });
                            }
                            (*l as u16) ^ MSI_SHORT_INT_MASK
                        }
                        _ => {
                            return Err(MsiError::DataIntegrity {
                                context: IntegrityContext::RecordSerialization,
                                reason: format!("expected short integer, got {field:?}"),
                            });
                        }
                    };
                    out.extend_from_slice(&val.to_le_bytes());
                }
                DataType::Long => {
                    let val = match field {
                        FieldValue::Long(l) => (*l as u32) ^ MSI_LONG_INT_MASK,
                        FieldValue::Null => MSI_LONG_NULL_RAW,
                        FieldValue::Short(s) => (i32::from(*s) as u32) ^ MSI_LONG_INT_MASK,
                        _ => {
                            return Err(MsiError::DataIntegrity {
                                context: IntegrityContext::RecordSerialization,
                                reason: format!("expected long integer, got {field:?}"),
                            });
                        }
                    };
                    out.extend_from_slice(&val.to_le_bytes());
                }
                DataType::String { .. } | DataType::Stream => {
                    let str_id = match field {
                        FieldValue::String(ref s) => pool.add_string(s),
                        FieldValue::Stream(id) => id.get(),
                        _ => 0,
                    };

                    if string_index_size == 3 {
                        let b = str_id.to_le_bytes();
                        out.extend_from_slice(&b[0..3]);
                    } else {
                        out.extend_from_slice(&(str_id as u16).to_le_bytes());
                    }
                }
            }
        }

        Ok(out)
    }

    /// Deserializes a record from raw binary bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Slice containing record bytes.
    /// * `layout` - Physical table layout.
    /// * `pool` - String pool used to resolve string indices.
    /// * `string_index_size` - Size of string pool index (2 or 3 bytes).
    ///
    /// # Returns
    ///
    /// Reconstructed [`Record`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::RecordLengthMismatch`] or string pool retrieval errors.
    #[allow(
        clippy::cast_possible_wrap,
        reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
    )]
    pub fn deserialize(
        bytes: &[u8],
        layout: &PhysicalTableLayout<'_>,
        pool: &StringPool,
        string_index_size: usize,
    ) -> Result<Self> {
        let columns = layout.columns();
        let expected_size: usize = columns
            .iter()
            .map(|c| c.data_type.record_field_size(string_index_size))
            .sum();

        if bytes.len() < expected_size {
            return Err(MsiError::RecordLengthMismatch {
                expected: expected_size,
                actual: bytes.len(),
            });
        }

        let mut logical_fields = vec![FieldValue::Null; columns.len()];
        let mut cursor = 0;

        // 1.1 Sequential Column Stream Ordering
        for (i, col) in columns.iter().enumerate() {
            let field_val = match col.data_type {
                DataType::Short => {
                    let raw = crate::error::read_u16_le(bytes, cursor);
                    cursor = cursor.saturating_add(2);
                    if raw == 0x0000 {
                        FieldValue::Null
                    } else {
                        FieldValue::Short((raw ^ MSI_SHORT_INT_MASK) as i16)
                    }
                }
                DataType::Long => {
                    let raw = crate::error::read_u32_le(bytes, cursor);
                    cursor = cursor.saturating_add(4);
                    if raw == MSI_LONG_NULL_RAW {
                        FieldValue::Null
                    } else {
                        FieldValue::Long((raw ^ MSI_LONG_INT_MASK) as i32)
                    }
                }
                DataType::String { .. } => {
                    let str_id = Self::read_pool_id_at(bytes, &mut cursor, string_index_size);
                    if str_id == 0 {
                        if col.nullable {
                            FieldValue::Null
                        } else {
                            FieldValue::String(String::new())
                        }
                    } else {
                        FieldValue::String(pool.get_string(str_id)?.to_string())
                    }
                }
                DataType::Stream => {
                    let str_id = Self::read_pool_id_at(bytes, &mut cursor, string_index_size);
                    if str_id == 0 {
                        FieldValue::Null
                    } else {
                        FieldValue::Stream(StringPoolId::new(str_id))
                    }
                }
            };

            crate::error::slice_set(logical_fields.as_mut(), i, field_val);
        }

        Ok(Self::with_fields(logical_fields))
    }
}

#[cfg(test)]
mod tests {
    /// Tests deserializing null stream and 3-byte string pool index fields.
    #[test]
    fn test_field_value_deserialize_null_stream_and_string_3_byte_index() -> Result<()> {
        let mut pool = StringPool::new(1252);

        let col_stream = ColumnDef::new("Col1", DataType::Stream);
        let stream_null_bytes = [0x00, 0x00, 0x00, 0x00];
        let val_stream = Record::deserialize_field(&stream_null_bytes, &col_stream, &pool, 2)?;
        crate::check_eq!(val_stream, FieldValue::Null);

        let col_string = ColumnDef::new("Col2", DataType::String { max_len: 255 });
        let string_null_bytes = [0x00, 0x00, 0x00, 0x00];
        let val_string = Record::deserialize_field(&string_null_bytes, &col_string, &pool, 3)?;
        crate::check_eq!(val_string, FieldValue::Null);

        pool.add_string("TestString");
        // We know "TestString" will be ID 1 (or at least non-zero).
        // We can just construct a 3 byte stream with value 1: 0x01, 0x00, 0x00, 0x00
        let string_valid_bytes = [0x01, 0x00, 0x00, 0x00];
        let val_string2 = Record::deserialize_field(&string_valid_bytes, &col_string, &pool, 3)?;
        crate::check_eq!(val_string2, FieldValue::String("TestString".to_string()));

        // Exercise Short (null & non-null), Long (null & non-null), non-null Stream, invalid String pool ID, push_field, and fields_mut
        let col_short = ColumnDef::new("S", DataType::Short);
        crate::check_eq!(
            Record::deserialize_field(&[0x00, 0x00], &col_short, &pool, 2)?,
            FieldValue::Null
        );
        crate::check_eq!(
            Record::deserialize_field(&[0x05, 0x80], &col_short, &pool, 2)?,
            FieldValue::Short(5)
        );
        let col_long = ColumnDef::new("L", DataType::Long);
        crate::check_eq!(
            Record::deserialize_field(&[0x00, 0x00, 0x00, 0x00], &col_long, &pool, 2)?,
            FieldValue::Null
        );
        crate::check_eq!(
            Record::deserialize_field(&[0x07, 0x00, 0x00, 0x80], &col_long, &pool, 2)?,
            FieldValue::Long(7)
        );
        crate::check_eq!(
            Record::deserialize_field(&[0x03, 0x00], &col_stream, &pool, 2)?,
            FieldValue::Stream(StringPoolId::new(3))
        );
        crate::check!(matches!(
            Record::deserialize_field(&[0x99, 0x00], &col_string, &pool, 2),
            Err(MsiError::DataIntegrity { .. })
        ));

        let mut mut_rec = Record::new();
        mut_rec.push_field(FieldValue::Short(1));
        crate::error::slice_set(mut_rec.fields_mut(), 0, FieldValue::Short(2));
        crate::check_eq!(mut_rec.get(0), Some(&FieldValue::Short(2)));
        Ok(())
    }
    use super::*;
    use crate::database::string_pool::CODEPAGE_UTF8;

    /// Helper to serialize a record and return its bytes, or empty vector on error.
    ///
    /// # Arguments
    ///
    /// * `rec` - Record to serialize.
    /// * `cols` - Column definitions.
    /// * `pool` - String pool.
    /// * `str_bytes` - String id byte width (2 or 3).
    ///
    /// # Returns
    ///
    /// Vector of bytes on success, or empty vector on serialization failure.
    #[allow(
        clippy::option_if_let_else,
        reason = "Explicit match/if-let control flow is clearer than nested map_or_else closures"
    )]
    #[allow(
        clippy::manual_unwrap_or_default,
        reason = "Explicit match arm documents fallback value semantics clearly"
    )]
    fn try_serialize(
        rec: &Record,
        cols: &[ColumnDef],
        pool: &mut StringPool,
        str_bytes: usize,
    ) -> Vec<u8> {
        let Ok(layout) = PhysicalTableLayout::new(cols, false) else {
            return Vec::new();
        };
        match rec.serialize(&layout, pool, str_bytes) {
            Ok(b) => b,
            Err(_) => Vec::new(),
        }
    }

    /// Helper to deserialize a record and return a vector containing it, or empty vector on error.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Serialized bytes.
    /// * `cols` - Column definitions.
    /// * `pool` - String pool.
    /// * `str_bytes` - String id byte width.
    ///
    /// # Returns
    ///
    /// Vector containing [`Record`] on success, or empty vector on failure.
    #[allow(
        clippy::option_if_let_else,
        reason = "Explicit match/if-let control flow is clearer than nested map_or_else closures"
    )]
    fn try_deserialize(
        bytes: &[u8],
        cols: &[ColumnDef],
        pool: &StringPool,
        str_bytes: usize,
    ) -> Vec<Record> {
        let Ok(layout) = PhysicalTableLayout::new(cols, false) else {
            return Vec::new();
        };
        match Record::deserialize(bytes, &layout, pool, str_bytes) {
            Ok(r) => vec![r],
            Err(_) => Vec::new(),
        }
    }

    /// Tests serialization and deserialization with sequential logic (no reordering anymore).
    #[test]
    fn test_record_layout_reordering() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);

        let cols = vec![
            ColumnDef::new("Value", DataType::String { max_len: 255 }).nullable(),
            ColumnDef::new("Name", DataType::String { max_len: 72 }).primary_key(),
            ColumnDef::new("Id", DataType::Short),
        ];

        let rec = Record::with_fields(vec![
            FieldValue::String("MyValue".to_string()), // Logical 0
            FieldValue::String("MyName".to_string()),  // Logical 1
            FieldValue::Short(123),                    // Logical 2
        ]);

        let bytes = try_serialize(&rec, &cols, &mut pool, 2);

        // Expected bytes sequentially:
        // Value string id = 1
        // Name string id = 2
        // Id short = 123 ^ 0x8000 = 0x807B -> 7B 80

        let expected_bytes = vec![
            0x01, 0x00, // Value (str id = 1)
            0x02, 0x00, // Name (str id = 2)
            0x7B, 0x80, // Id (short = 123)
        ];

        assert_eq!(bytes, expected_bytes);

        let des_rec = try_deserialize(&bytes, &cols, &pool, 2);
        assert_eq!(des_rec.len(), 1);

        assert_eq!(
            des_rec.first().and_then(|r| r.get(0)),
            Some(&FieldValue::String("MyValue".to_string()))
        );
        assert_eq!(
            des_rec.first().and_then(|r| r.get(1)),
            Some(&FieldValue::String("MyName".to_string()))
        );
        assert_eq!(
            des_rec.first().and_then(|r| r.get(2)),
            Some(&FieldValue::Short(123))
        );
    }

    /// Tests basic record mutations and schema validation.
    #[test]
    fn test_record_basic_and_validation() {
        let mut r = Record::new();
        assert!(r.is_empty());
        r.push(FieldValue::String("Comp1".to_string()));
        r.push(FieldValue::Short(1));
        r.push(FieldValue::Null);
        assert_eq!(r.len(), 3);
        assert!(!r.is_empty());
        assert_eq!(r.get(0), Some(&FieldValue::String("Comp1".to_string())));
        assert_eq!(r.get(3), None);

        let cols = vec![
            ColumnDef::new("Name", DataType::String { max_len: 10 }),
            ColumnDef::new("Attr", DataType::Short),
            ColumnDef::new("Desc", DataType::String { max_len: 50 }).nullable(),
        ];

        assert_eq!(r.validate("TestTable", &cols), Ok(()));

        // Mismatched length
        let bad_cols = vec![ColumnDef::new("Name", DataType::Short)];
        assert!(r.validate("TestTable", &bad_cols).is_err());

        // Null in non-nullable column
        let non_null_cols = vec![
            ColumnDef::new("Name", DataType::String { max_len: 10 }),
            ColumnDef::new("Attr", DataType::Short),
            ColumnDef::new("Desc", DataType::String { max_len: 50 }), // Non-nullable!
        ];
        assert!(r.validate("TestTable", &non_null_cols).is_err());

        // String length exceeded
        let too_short_cols = vec![
            ColumnDef::new("Name", DataType::String { max_len: 2 }),
            ColumnDef::new("Attr", DataType::Short),
            ColumnDef::new("Desc", DataType::String { max_len: 50 }).nullable(),
        ];
        assert!(r.validate("TestTable", &too_short_cols).is_err());

        // Type mismatch
        let type_mismatch_cols = vec![
            ColumnDef::new("Name", DataType::Long),
            ColumnDef::new("Attr", DataType::Short),
            ColumnDef::new("Desc", DataType::String { max_len: 50 }).nullable(),
        ];
        assert!(r.validate("TestTable", &type_mismatch_cols).is_err());
    }

    /// Tests 2-byte string pool ID serialization and deserialization roundtrip.
    #[test]
    fn test_record_roundtrip_2byte() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![
            ColumnDef::new("ColShort", DataType::Short),
            ColumnDef::new("ColLong", DataType::Long),
            ColumnDef::new("ColStr", DataType::String { max_len: 64 }),
            ColumnDef::new("ColNullShort", DataType::Short).nullable(),
            ColumnDef::new("ColNullLong", DataType::Long).nullable(),
            ColumnDef::new("ColNullStr", DataType::String { max_len: 64 }).nullable(),
            ColumnDef::new("ColNullShortVal", DataType::Short).nullable(),
            ColumnDef::new("ColNullLongVal", DataType::Long).nullable(),
            ColumnDef::new("ColStream", DataType::Stream),
        ];

        assert_eq!(try_serialize(&Record::new(), &cols, &mut pool, 2).len(), 0);
        assert_eq!(try_deserialize(&[], &cols, &pool, 2).len(), 0);

        let stream_id = pool.add_string("DataStreamName");

        let r = Record::with_fields(vec![
            FieldValue::Short(42),
            FieldValue::Long(100_000),
            FieldValue::String("Hello".to_string()),
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Null,
            FieldValue::Short(77),
            FieldValue::Long(888),
            FieldValue::Stream(StringPoolId::new(stream_id)),
        ]);

        let bytes = try_serialize(&r, &cols, &mut pool, 2);
        assert_ne!(bytes.len(), 0);
        let des_res = try_deserialize(&bytes, &cols, &pool, 2);
        assert_eq!(des_res, vec![r]);
    }

    /// Tests 3-byte string pool ID serialization and deserialization roundtrip.
    #[test]
    fn test_record_roundtrip_3byte() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![
            ColumnDef::new("ColStr", DataType::String { max_len: 0 }),
            ColumnDef::new("ColStream", DataType::Stream),
        ];

        let stream_id = pool.add_string("BigStream");
        let r = Record::with_fields(vec![
            FieldValue::String("World".to_string()),
            FieldValue::Stream(StringPoolId::new(stream_id)),
        ]);

        let bytes = try_serialize(&r, &cols, &mut pool, 3);
        assert_ne!(bytes.len(), 0);
        let des_res = try_deserialize(&bytes, &cols, &pool, 3);
        assert_eq!(des_res, vec![r]);
    }

    /// Tests [`Record::push_field`].
    #[test]
    fn test_record_push_field() {
        let mut r = Record::new();
        r.push_field(FieldValue::Short(5));
        assert_eq!(r.fields.len(), 1);
        assert_eq!(
            r.fields.first().cloned().unwrap_or_default(),
            FieldValue::Short(5)
        );
    }

    /// Tests [`FieldValue`] display formatting and helper methods.
    #[test]
    fn test_field_value_display_and_helpers() {
        assert_eq!(format!("{}", FieldValue::Short(10)), "10");
        assert_eq!(format!("{}", FieldValue::Long(20)), "20");
        assert_eq!(format!("{}", FieldValue::String("abc".to_string())), "abc");
        assert_eq!(
            format!("{}", FieldValue::Stream(StringPoolId::new(1))),
            "StringPool#1"
        );
        assert_eq!(format!("{}", FieldValue::Null), "NULL");
        assert!(FieldValue::Null.is_null());
        assert!(!FieldValue::Short(5).is_null());
    }

    /// Tests record error cases and boundary conditions.
    #[test]
    fn test_record_errors() -> Result<()> {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![ColumnDef::new("Col1", DataType::Short)];
        let layout = PhysicalTableLayout::new(&cols, false)?;
        let r = Record::new(); // 0 fields, but 1 column expected
        crate::check_eq!(r.fields().len(), 0);
        crate::check!(r.serialize(&layout, &mut pool, 2).is_err());
        crate::check!(Record::deserialize(&[], &layout, &pool, 2).is_err());

        // Test non-nullable string with str_id 0 and stream with str_id 0
        let zero_cols = vec![
            ColumnDef::new("NonNullableStr", DataType::String { max_len: 10 }), // non-nullable!
            ColumnDef::new("NullableStream", DataType::Stream),
            ColumnDef::new("ShortFallback", DataType::Short),
            ColumnDef::new("LongFallback", DataType::Long),
        ];

        // bytes with: 0 (str_id 0), 0 (stream_id 0), short 0, long 0
        let mut raw_bytes = Vec::new();
        raw_bytes.extend_from_slice(&0u16.to_le_bytes()); // string id 0
        raw_bytes.extend_from_slice(&0u16.to_le_bytes()); // stream id 0
        raw_bytes.extend_from_slice(&0u16.to_le_bytes()); // short
        raw_bytes.extend_from_slice(&0u32.to_le_bytes()); // long

        let des_zero = try_deserialize(&raw_bytes, &zero_cols, &pool, 2);
        for rec in des_zero {
            crate::check_eq!(rec.get(0), Some(&FieldValue::String(String::new())));
            crate::check_eq!(rec.get(1), Some(&FieldValue::Null));
        }

        // Test fallback serialization when mismatched field types provided
        let fallback_rec = Record::with_fields(vec![
            FieldValue::Short(1),                  // Mismatched field for String
            FieldValue::Long(2),                   // Mismatched field for Stream
            FieldValue::String("NaN".to_string()), // Mismatched field for Short
            FieldValue::String("NaN".to_string()), // Mismatched field for Long
        ]);
        let ser_fallback = try_serialize(&fallback_rec, &zero_cols, &mut pool, 2);
        crate::check_eq!(ser_fallback.len(), 0); // Serialization now fails correctly

        // Test Record::set and Record::fields_mut
        let mut test_rec = Record::with_fields(vec![FieldValue::Short(10), FieldValue::Short(20)]);
        test_rec.set(0, FieldValue::Long(100));
        test_rec.set(5, FieldValue::Null); // out of bounds check
        crate::check_eq!(test_rec.get(0), Some(&FieldValue::Long(100)));
        crate::error::slice_set(
            test_rec.fields_mut(),
            1,
            FieldValue::String("mutated".to_string()),
        );
        crate::check_eq!(
            test_rec.get(1),
            Some(&FieldValue::String("mutated".to_string()))
        );
        Ok(())
    }

    /// Tests short integer serialization boundaries and hex output.
    #[test]
    fn test_short_integer_serialization_exhaustive() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![ColumnDef::new("Col1", DataType::Short)];

        let cases = vec![
            (FieldValue::Short(0), vec![0x00, 0x80]),
            (FieldValue::Short(1), vec![0x01, 0x80]),
            (FieldValue::Short(32767), vec![0xFF, 0xFF]),
            (FieldValue::Short(-1), vec![0xFF, 0x7F]),
            (FieldValue::Short(i16::MIN), vec![0x00, 0x00]), // -32768 is physically identical to NULL
            (FieldValue::Null, vec![0x00, 0x00]),
        ];

        for (field_val, expected_bytes) in cases {
            let r = Record::with_fields(vec![field_val.clone()]);
            let bytes = try_serialize(&r, &cols, &mut pool, 2);
            assert_eq!(bytes, expected_bytes);

            let des_res = try_deserialize(&bytes, &cols, &pool, 2);
            assert_eq!(des_res.len(), 1);

            // i16::MIN and Null both deserialize back to Null
            let expected_des = if field_val == FieldValue::Short(i16::MIN) {
                FieldValue::Null
            } else {
                field_val
            };
            assert_eq!(
                des_res.first().cloned().unwrap_or_default().get(0),
                Some(&expected_des)
            );
        }
    }

    /// Tests long integer serialization boundaries and hex output.
    #[test]
    fn test_long_integer_serialization_exhaustive() {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![ColumnDef::new("Col1", DataType::Long)];

        let cases = vec![
            (FieldValue::Long(0), vec![0x00, 0x00, 0x00, 0x80]), // 0 -> 0x8000_0000
            (FieldValue::Long(1), vec![0x01, 0x00, 0x00, 0x80]),
            (FieldValue::Long(1963), vec![0xAB, 0x07, 0x00, 0x80]),
            (FieldValue::Long(69_707_928), vec![0x98, 0xA8, 0x27, 0x84]), // 69_707_928 ^ 0x80000000 = 0x8427A898
            (FieldValue::Long(-1), vec![0xFF, 0xFF, 0xFF, 0x7F]),
            (FieldValue::Long(i32::MIN + 1), vec![0x01, 0x00, 0x00, 0x00]), // -2147483647
            (FieldValue::Long(i32::MIN), vec![0x00, 0x00, 0x00, 0x00]),     // -2147483648 -> NULL
            (FieldValue::Null, vec![0x00, 0x00, 0x00, 0x00]),               // MSI_LONG_NULL_RAW
        ];

        for (field_val, expected_bytes) in cases {
            let r = Record::with_fields(vec![field_val.clone()]);
            let bytes = try_serialize(&r, &cols, &mut pool, 2);
            assert_eq!(bytes, expected_bytes);

            let des_res = try_deserialize(&bytes, &cols, &pool, 2);
            assert_eq!(des_res.len(), 1);

            // i32::MIN and Null both deserialize back to Null
            let expected_des = if field_val == FieldValue::Long(i32::MIN) {
                FieldValue::Null
            } else {
                field_val
            };
            assert_eq!(
                des_res.first().cloned().unwrap_or_default().get(0),
                Some(&expected_des)
            );
        }
    }

    /// Tests integer data integrity errors during serialization.
    #[test]
    fn test_integer_data_integrity() -> Result<()> {
        let mut pool = StringPool::new(CODEPAGE_UTF8);

        let cols_short = vec![ColumnDef::new("Col1", DataType::Short)];
        let layout_short = PhysicalTableLayout::new(&cols_short, false)?;

        let r_out_of_bounds = Record::with_fields(vec![FieldValue::Long(32768)]);
        let res = r_out_of_bounds.serialize(&layout_short, &mut pool, 2);
        crate::check!(res.is_err());

        let r_out_of_bounds2 = Record::with_fields(vec![FieldValue::Long(-32769)]);
        let res2 = r_out_of_bounds2.serialize(&layout_short, &mut pool, 2);
        crate::check!(res2.is_err());

        let r_wrong_type = Record::with_fields(vec![FieldValue::String("NaN".to_string())]);
        let res3 = r_wrong_type.serialize(&layout_short, &mut pool, 2);
        crate::check!(res3.is_err());

        let cols_long = vec![ColumnDef::new("Col1", DataType::Long)];
        let layout_long = PhysicalTableLayout::new(&cols_long, false)?;

        let r_wrong_type_long = Record::with_fields(vec![FieldValue::String("NaN".to_string())]);
        let res4 = r_wrong_type_long.serialize(&layout_long, &mut pool, 2);
        crate::check!(res4.is_err());
        Ok(())
    }

    /// Tests stream buffers, cursor operations, and additional serialization branches on [`Record`].
    #[test]
    fn test_record_extra_coverage() -> Result<()> {
        let mut pool = StringPool::new(CODEPAGE_UTF8);
        let cols = vec![ColumnDef::new("Col1", DataType::Short)];
        let layout = PhysicalTableLayout::new(&cols, false)?;

        // Line 374-375
        crate::check!(Record::deserialize(&[0; 0], &layout, &pool, 2).is_err());

        // Line 487: Stream str_id == 0 -> Null
        let cols_stream = vec![ColumnDef::new("Col1", DataType::Stream)];
        let layout_stream = PhysicalTableLayout::new(&cols_stream, false)?;
        let des = Record::deserialize(&[0, 0], &layout_stream, &pool, 2)?;
        crate::check_eq!(crate::error::slice_get(des.fields(), 0)?, &FieldValue::Null);

        // try_serialize fail
        crate::check_eq!(
            try_serialize(
                &Record::with_fields(vec![FieldValue::Long(32768)]),
                &cols,
                &mut pool,
                2
            )
            .len(),
            0
        );

        // Lines 285-286: Long to Short valid
        let r_long_to_short = Record::with_fields(vec![FieldValue::Long(123)]);
        let serialized_short = r_long_to_short.serialize(&layout, &mut pool, 2)?;
        crate::check_eq!(serialized_short, vec![0x7B, 0x80]);

        // Line 300: Short to Long valid
        let cols_long = vec![ColumnDef::new("Col1", DataType::Long)];
        let layout_long = PhysicalTableLayout::new(&cols_long, false)?;
        let r_short_to_long = Record::with_fields(vec![FieldValue::Short(123)]);
        let serialized_long = r_short_to_long.serialize(&layout_long, &mut pool, 2)?;
        crate::check_eq!(serialized_long, vec![123, 0, 0, 128]);

        // Lines 483 and 511: try_serialize and try_deserialize with invalid cols
        let bad_cols = vec![ColumnDef::new("BadCol", DataType::Stream).primary_key()];
        crate::check_eq!(
            try_serialize(&Record::new(), &bad_cols, &mut pool, 2),
            Vec::<u8>::new()
        );
        crate::check_eq!(
            try_deserialize(&[], &bad_cols, &pool, 2),
            Vec::<Record>::new()
        );

        // Stream buffer operations and clear_data coverage
        let mut stream_rec = Record::with_fields(vec![FieldValue::Null, FieldValue::Null]);
        stream_rec.set_stream_bytes(5, vec![1, 2, 3]); // out of bounds no-op
        crate::check_eq!(stream_rec.stream_len(1), None);
        crate::check_eq!(stream_rec.stream_remaining(1), None);
        crate::check!(!stream_rec.reset_stream_cursor(1));
        let mut out_buf = [0u8; 2];
        crate::check_eq!(stream_rec.read_stream_bytes(1, &mut out_buf), None);

        stream_rec.set_stream_bytes(1, vec![10, 20, 30, 40]);
        crate::check_eq!(stream_rec.stream_len(1), Some(4));
        crate::check_eq!(stream_rec.get_stream_bytes(1), Some(&[10, 20, 30, 40][..]));
        crate::check_eq!(stream_rec.get_stream_bytes(0), None);
        crate::check_eq!(stream_rec.stream_remaining(1), Some(4));
        crate::check_eq!(stream_rec.read_stream_bytes(1, &mut out_buf), Some(2));
        crate::check_eq!(out_buf, [10, 20]);
        crate::check_eq!(stream_rec.stream_remaining(1), Some(2));
        crate::check!(stream_rec.reset_stream_cursor(1));
        crate::check_eq!(stream_rec.stream_remaining(1), Some(4));

        // Overwriting a stream field with a non-stream removes the stream buffer
        stream_rec.set(1, FieldValue::Stream(StringPoolId::new(2)));
        crate::check_eq!(stream_rec.stream_len(1), Some(4));
        stream_rec.set(1, FieldValue::Long(99));
        crate::check_eq!(stream_rec.stream_len(1), None);

        stream_rec.set_stream_bytes(0, vec![1, 2]);
        stream_rec.clear_data();
        crate::check_eq!(stream_rec.get(0), Some(&FieldValue::Null));
        crate::check_eq!(stream_rec.stream_len(0), None);

        let typed_rec = Record::with_fields(vec![
            FieldValue::String("hello".to_string()),
            FieldValue::Short(42),
            FieldValue::Long(9000),
            FieldValue::Null,
        ]);
        crate::check_eq!(typed_rec.get_str(0), Some("hello"));
        crate::check_eq!(typed_rec.get_str(1), None);
        crate::check_eq!(typed_rec.get_str(9), None);
        crate::check_eq!(typed_rec.get_i16(1), Some(42));
        crate::check_eq!(typed_rec.get_i16(2), None);
        crate::check_eq!(typed_rec.get_i32(1), Some(42));
        crate::check_eq!(typed_rec.get_i32(2), Some(9000));
        crate::check_eq!(typed_rec.get_i32(3), None);
        Ok(())
    }
}
