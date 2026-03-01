// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

contract EdgeCases {
    mapping(address => mapping(bytes32 => uint256)) public nestedMapping;
    mapping(bytes32 => bool) public flags;

    uint8   public u8val;
    uint16  public u16val;
    uint32  public u32val;
    uint64  public u64val;
    uint128 public u128val;
    uint256 public u256val;

    int8   public i8val;
    int16  public i16val;
    int32  public i32val;
    int64  public i64val;
    int128 public i128val;
    int256 public i256val;

    bytes4  public selector;
    bytes16 public partialHash;
    bytes32 public fullHash;
    bytes   public dynamicBytes;
    string  public label;
    bool    public flag;
    address public target;

    event AllTypes(
        address indexed who,
        uint256 amount,
        bytes32 hash,
        bool    flag,
        string  label
    );

    error TypedError(address caller, uint256 code, bytes32 context);

    function allPrimitives(
        uint8   a,
        uint16  b,
        uint32  c,
        uint64  d,
        uint128 e,
        uint256 f,
        int8    g,
        int16   h,
        int32   i,
        int64   j,
        int128  k,
        int256  l
    ) external pure returns (uint256) {
        return f;
    }

    function withBytes(
        bytes4  sel,
        bytes16 half,
        bytes32 full,
        bytes   calldata data
    ) external pure returns (bytes32) {
        return full;
    }

    function withStrings(
        string calldata name,
        string calldata symbol
    ) external pure returns (string memory) {
        return name;
    }

    function withNested(
        address owner,
        bytes32 key,
        uint256 amount
    ) external returns (bool) {
        nestedMapping[owner][key] = amount;
        return true;
    }

    function noParams() external pure returns (bool) {
        return true;
    }

    function multiReturn() external pure returns (uint256, address, bool) {
        return (1, address(0), true);
    }

    function payableFunc() external payable returns (uint256) {
        return msg.value;
    }

    receive() external payable {}

    fallback() external {}
}
