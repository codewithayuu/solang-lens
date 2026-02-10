// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

contract DeFiVault {
    struct Position {
        uint256 amount;
        uint256 entryTimestamp;
        address owner;
        bool active;
    }

    mapping(address => Position) public positions;
    mapping(address => mapping(address => uint256)) public allowances;
    mapping(bytes32 => bool) public usedSignatures;

    address public governance;
    uint256 public totalLocked;
    bytes32 public merkleRoot;

    event Deposited(address indexed user, uint256 amount, uint256 timestamp);
    event Withdrawn(address indexed user, uint256 amount);
    event GovernanceTransferred(address indexed previous, address indexed next);

    error PositionNotFound(address user);
    error InvalidSignature(bytes32 hash);
    error InsufficientCollateral(uint256 required, uint256 provided);

    modifier onlyGovernance() {
        require(msg.sender == governance, "not governance");
        _;
    }

    constructor(address _governance, bytes32 _merkleRoot) {
        governance = _governance;
        merkleRoot = _merkleRoot;
    }

    function deposit(uint256 amount) external payable {
        positions[msg.sender] = Position({
            amount: amount,
            entryTimestamp: block.timestamp,
            owner: msg.sender,
            active: true
        });
        totalLocked += amount;
        emit Deposited(msg.sender, amount, block.timestamp);
    }

    function withdraw(uint256 amount) external returns (uint256 withdrawn) {
        Position storage pos = positions[msg.sender];
        if (!pos.active) revert PositionNotFound(msg.sender);
        pos.amount -= amount;
        totalLocked -= amount;
        emit Withdrawn(msg.sender, amount);
        return amount;
    }

    function verifyAndExecute(
        bytes32 signatureHash,
        address target,
        uint256 value,
        bytes calldata data
    ) external onlyGovernance returns (bool success) {
        if (usedSignatures[signatureHash]) revert InvalidSignature(signatureHash);
        usedSignatures[signatureHash] = true;
        (success,) = target.call{value: value}(data);
    }

    function getPosition(address user)
        external
        view
        returns (uint256 amount, uint256 timestamp, bool active)
    {
        Position storage pos = positions[user];
        return (pos.amount, pos.entryTimestamp, pos.active);
    }

    function transferGovernance(address newGovernance) external onlyGovernance {
        emit GovernanceTransferred(governance, newGovernance);
        governance = newGovernance;
    }

    function computeHash(bytes32 a, bytes32 b) external pure returns (bytes32) {
        return keccak256(abi.encodePacked(a, b));
    }
}
