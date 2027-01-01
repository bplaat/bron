/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

// Formatting and parsing of cell values

if (!Uint8Array.fromBase64) {
    Uint8Array.fromBase64 = (string) => Uint8Array.from(atob(string), (char) => char.charCodeAt(0));
}

// Blobs travel as base64 over IPC and are shown and edited as UUIDs or hex bytes
const UUID_PATTERN = /^[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}$/i;

function hexFromBytes(bytes) {
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

export function base64FromBytes(bytes) {
    return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(''));
}

export function isUuidColumn(column) {
    return /uuid|guid/i.test(column.name) || /uuid|binary\s*\(\s*16\s*\)/i.test(column.type);
}

// 16 byte blobs are UUIDs when the column says so, or when they carry RFC 9562 version and variant
// bits, so other 16 byte values such as MD5 hashes stay hex
export function isUuidBytes(bytes, column) {
    if (bytes.length !== 16) return false;
    if (column && isUuidColumn(column)) return true;
    const version = bytes[6] >> 4;
    return version >= 1 && version <= 8 && (bytes[8] & 0xc0) === 0x80;
}

function formatBlob(base64, column) {
    const bytes = Uint8Array.fromBase64(base64);
    const hex = hexFromBytes(bytes);
    if (!isUuidBytes(bytes, column)) return hex;
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

// Accepts a UUID with or without dashes, or hex bytes with an optional 0x prefix and spaces
export function parseBlob(text) {
    const value = text.trim();
    const hex = UUID_PATTERN.test(value) ? value.replace(/-/g, '') : value.replace(/^0x/i, '').replace(/\s+/g, '');
    if (hex.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(hex)) return null;
    return Uint8Array.from(hex.match(/../g) || [], (byte) => parseInt(byte, 16));
}

// A time ordered UUIDv7, which keeps new primary keys clustered in index order
export function newUuid() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    const time = Date.now();
    for (let index = 0; index < 6; index++) bytes[index] = Math.floor(time / 2 ** (8 * (5 - index))) & 0xff;
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = hexFromBytes(bytes);
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function formatSqlValue(cell, isMysql) {
    if (cell.kind === 'null') return 'NULL';
    if (cell.kind === 'integer' || cell.kind === 'float') return String(cell.value);
    if (cell.kind === 'blob') return `X'${hexFromBytes(Uint8Array.fromBase64(cell.value)).toUpperCase()}'`;
    // MySQL treats backslashes in string literals as escapes by default
    const value = isMysql ? String(cell.value).replace(/\\/g, '\\\\') : String(cell.value);
    return `'${value.replace(/'/g, "''")}'`;
}

export function formatCellValue(cell, column) {
    if (cell.kind === 'null') return 'NULL';
    return cell.kind === 'blob' ? formatBlob(cell.value, column) : cell.value;
}
