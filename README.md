# solang-lens

A Rust CLI tool that compiles Solidity source files using
[Solang](https://github.com/hyperledger/solang) as a library and produces a
structured comparative analysis report showing how the same contract would be
expressed in the [Soroban Rust SDK](https://github.com/stellar/rs-soroban-sdk).

Built to support the Hyperledger Solang mentorship programme — specifically the
task of finding where Solang can be improved by understanding the semantic gap
between EVM/Solidity and the Soroban execution environment.

---

## What it does

| Step | Detail |
|------|--------|
| Parse | Reads `.sol` source, invokes Solang's `parse_and_resolve` |
| ABI extraction | Pulls function signatures, param/return types, events, custom errors |
| Type mapping | Maps every Solidity type to a Soroban equivalent with fidelity scoring |
| Stub generation | Emits `#[contract]` / `#[contractimpl]` Rust stubs with inline warnings |
| Divergence report | Type gaps · ABI deltas · calling convention notes · WASM analysis |
| WASM analysis | Parses emitted WASM binary via `wasmparser`: section sizes, imports, exports, globals, divergence checks |

---

## Build

```bash
git clone https://github.com/codewithayuu/solang-lens
cd solang-lens
cargo build --release
```

Requires a Rust toolchain with `wasm32-unknown-unknown` target available and
the system dependencies needed by Solang (LLVM 15+).

```bash
rustup target add wasm32-unknown-unknown
```

---

## Usage

```
solang-lens analyze <input.sol> [--json] [--output report.md]
solang-lens types          [--json]
solang-lens diff <a.sol> <b.sol>  [--json] [--output diff.md]
solang-lens wasm <input.sol>      [--json] [--output wasm.md]
```

---

## Sample input

```solidity
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

contract SimpleToken {
    address public owner;
    uint256 public totalSupply;
    mapping(address => uint256) public balances;

    event Transfer(address indexed from, address indexed to, uint256 amount);
    error InsufficientBalance(address account, uint256 required, uint256 available);

    constructor(uint256 _initialSupply) {
        owner = msg.sender;
        totalSupply = _initialSupply;
        balances[msg.sender] = _initialSupply;
    }

    function transfer(address to, uint256 amount) external returns (bool) {
        balances[msg.sender] -= amount;
        balances[to] += amount;
        emit Transfer(msg.sender, to, amount);
        return true;
    }

    function balanceOf(address account) external view returns (uint256) {
        return balances[account];
    }
}
```

---

## Sample output

```
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
 solang-lens — Divergence Report
 Source: simple.sol
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

╔══ Contract: SimpleToken ══════════════════════════════════════════════════════
║
║  ┌─ Summary ──────────────────────────────────────────────────────────────┐
║  │  Total functions      : 4
║  │  Cleanly mappable     : 1
║  │  Precision loss       : 2
║  │  Semantic shift       : 3
║  │  Unmappable           : 0
║  │  Missing in Soroban   : 1
║  │  Mapping score        : 62.5%
║  └────────────────────────────────────────────────────────────────────────┘
║
║  ┌─ Type System Gaps ────────────────────────────────────────────────────┐
║  │  uint256               → i128                    [precision-loss]
║  │    affects : transfer, balanceOf, constructor
║  │    note    : Solidity uint256 is 256-bit unsigned; i128 is 128-bi…
║  │
║  │  address               → Address                 [semantic-shift]
║  │    affects : transfer, balanceOf
║  │    note    : Solidity address is a 20-byte EVM account. Soroban A…
║  │
║  │  mapping(address => uint256) → Map<Address, i128> [semantic-shift]
║  │    affects : constructor
║  │    note    : Solidity mapping is a storage-level hash table with …
║  │
║  └────────────────────────────────────────────────────────────────────────┘
║
║  ┌─ ABI Surface Delta ───────────────────────────────────────────────────┐
║  │  [semantic-change] constructor
║  │    sig  : constructor(uint256 _initialSupply)
║  │    note : Solidity constructor maps to an `__init` function in So…
║  │
║  └────────────────────────────────────────────────────────────────────────┘
║
║  ┌─ Calling Convention Notes ────────────────────────────────────────────┐
║  │  [auth] msg.sender
║  │    soroban : env.invoker() / Address::require_auth()
║  │    note    : Solidity's msg.sender is implicit per-call. Soroban …
║  │
║  │  [lifecycle] constructor
║  │    soroban : pub fn init(env: Env, ...)
║  │    note    : Solidity constructors run at deploy time. In Soroban…
║  │
║  │  [observability] emit EventName(...)
║  │    soroban : env.events().publish((Symbol::new(&env, "topic"),), …
║  │    note    : Solidity events are indexed log entries with named f…
║  │
║  └────────────────────────────────────────────────────────────────────────┘
║
║  ┌─ WASM Characteristics ────────────────────────────────────────────────┐
║  │  Binary size          : 18.43 KB (18872 bytes)
║  │  Functions            : 24
║  │  Imports              : 11
║  │  Exports              : 3
║  │  Globals              : 2 (2 mutable)
║  │  Memories             : 1
║  │  Tables               : 1
║  │  Types                : 18
║  │  Data segments        : 1
║  │  Start function       : no
║  │  Soroban host imports : 0
║  │
║  │  Section breakdown:
║  │    type               : 312 B
║  │    import             : 187 B
║  │    function           : 28 B
║  │    memory             : 4 B
║  │    global             : 19 B
║  │    export             : 27 B
║  │    code               : 9.21 KB
║  │    data               : 42 B
║  │
║  │  Soroban reference:
║  │    typical binary  : 10–200 KB (stripped, no debug info)
║  │    typical imports : 5–30 host function imports from the `e` module
║  │    metering model  : CPU instructions + read/write bytes + event bytes
║  │
║  ┌─ WASM Divergences ─────────────────────────────────────────────────────┐
║  │  ✗ [imports     ] 11 EVM-specific host import(s) detected
║  │    Imports target the EVM host interface and will not resolve in …
║  │
║  │  ⚠ [exports     ] memory not exported
║  │    Soroban requires the linear memory to be exported as `memory`…
║  │
║  │  ⚠ [tables      ] 1 WASM table(s) found
║  │    Soroban supports function tables but indirect calls via call_i…
║  │
║  │  · [globals     ] 2 mutable global(s)
║  │    Mutable globals are used by Solang for EVM scratch space / st…
║  │
║  │  · [imports     ] no Soroban host imports detected
║  │    This binary imports from non-Soroban modules only. A native S…
║  │
║  └────────────────────────────────────────────────────────────────────────┘
╚══

┌─ Global Notes ─────────────────────────────────────────────────────────────┐
│ • Soroban contracts compile to WASM32 with a restricted host interface
│ • Solidity's ABI encoding has no direct Soroban equivalent
│ • Reentrancy guards are unnecessary in Soroban
│ • Gas metering is replaced by Soroban's resource fee model
└────────────────────────────────────────────────────────────────────────────┘
```

---

## Running the tests

```bash
cargo test
cargo test mapper_tests
cargo test generator_tests
cargo test report_tests
cargo test wasm_tests
```

---

## Analysis notes

### 1. `uint256` is the single largest source of friction

Every ERC-20-style contract uses `uint256` for token amounts. Soroban's native
numeric type for large integers is `i128` — 128-bit **signed**, not 256-bit
unsigned. The signed/unsigned mismatch and the halved bit width mean that any
contract storing values above `i128::MAX` (≈ 1.7 × 10³⁸) silently overflows.
Solang would benefit from a lint pass that detects `uint256` usage and suggests
either `i128` (with documented range constraint) or `soroban_sdk::U256` (the
host-allocated 256-bit type that incurs higher resource fees).

### 2. `msg.sender` implicit context vs. explicit `require_auth()` 

Solidity's `msg.sender` is a free variable available in every function frame.
Soroban has no such implicit context — callers must invoke `require_auth()` on
the `Address` value passed as a parameter, and the host enforces the auth tree
across the full call stack. This is architecturally safer (no reentrancy, no
ambient authority) but means every access-controlled Solidity function requires
a structural rewrite: the caller identity must become an explicit parameter.
Solang could detect `msg.sender` usage patterns and emit a migration hint in
its Soroban output mode.

### 3. EVM host imports are entirely incompatible

Solang targeting EVM emits WASM that imports from an `ethereum` host module
(functions like `getCallDataSize`, `callDataCopy`, `storageLoad`,
`storageStore`). The Soroban host exposes none of these — its host interface
lives in the `e` module with a completely different ABI. The WASM binary
produced by `solang --target evm` is structurally valid WASM but will fail
to instantiate in the Soroban VM at the import resolution step. Solang needs a
dedicated `--target soroban` backend that replaces every EVM host call with the
equivalent Soroban host function or removes it where no equivalent exists.

---

## Known limitations

| Area | Limitation |
|------|-----------|
| Solang target | Analysis uses `Target::EVM`; a `Target::Soroban` does not yet exist in Solang — this is the gap the tool is designed to surface |
| WASM emission | Requires LLVM; in CI environments without LLVM the WASM section will report "no output" and skip the binary analysis |
| Type mapping | Struct types, enums, and user-defined value types fall through to `unmappable` — full mapping requires Solang's resolved type graph |
| Nested generics | `mapping(K => mapping(K2 => V))` parsing is single-level; deeply nested generics are approximated |
| Snapshot tests | Snapshots are declarative fixtures, not auto-generated — they must be updated manually when output format changes |
| Soroban SDK version | Soroban SDK is pre-1.0 and its types evolve rapidly; the mapping table reflects the SDK state as of early 2025 |
