# Architecture Overview — libdeflate_nrp

> Keep this document concise and high-signal so any engineer or coding agent can understand the system in one read. Update it when boundaries or data flows change.

## System Summary

Zero-dependency `#![no_std]` + `alloc` crate organized into `src/compress.rs` (levels 0..=12 matchfinding and forward-DP block emission), `src/decompress.rs` (zero-allocation two-level Huffman decoding), `src/gzip.rs` (RFC 1952 headers/FHCRC), and `src/crc32.rs`.

## Components & Boundaries

| Component | Location | Responsibility |
| :--- | :--- | :--- |
| _TBD_ | _TBD_ | _Populate as core modules are created._ |

## Key Invariants & Contracts

Zero external dependencies, `#![forbid(unsafe_code)]`, `#![no_std]` + `alloc` compatibility, zero-allocation decompression, and byte-for-byte parity with `libdeflate` v1.26 at levels 0 and 2-9.

## External Integrations & Data Stores

- _List external APIs, databases, queues, or third-party services as they are added._

## Decision History

Significant architectural choices are recorded in [`docs/decisions/`](./decisions/0000-template.md).
