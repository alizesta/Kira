"""Schema evolution and versioning for Harness contracts (HNS-021)."""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Callable
from enum import Enum


class CompatibilityLevel(str, Enum):
    """Schema compatibility levels."""
    BACKWARD = "backward"      # New schema can read old data
    FORWARD = "forward"        # Old schema can read new data
    FULL = "full"              # Both backward and forward
    NONE = "none"              # Breaking change


@dataclass(frozen=True)
class SchemaVersion:
    """Schema version with compatibility info."""
    major: int
    minor: int
    patch: int
    compatibility: CompatibilityLevel = CompatibilityLevel.FULL

    def __str__(self) -> str:
        return f"{self.major}.{self.minor}.{self.patch}"

    @classmethod
    def parse(cls, version: str) -> "SchemaVersion":
        parts = version.split(".")
        major = int(parts[0]) if parts else 1
        minor = int(parts[1]) if len(parts) > 1 else 0
        patch = int(parts[2]) if len(parts) > 2 else 0
        return cls(major=major, minor=minor, patch=patch)

    def is_compatible_with(self, other: "SchemaVersion") -> bool:
        """Check if this version is compatible with another."""
        if self.major != other.major:
            return False
        if self.compatibility == CompatibilityLevel.NONE:
            return False
        return True


# Current contract schema version
CONTRACT_SCHEMA_VERSION = SchemaVersion(major=1, minor=0, patch=0, compatibility=CompatibilityLevel.FULL)
V1_FROZEN = False  # Set to True after vertical slice validation


@dataclass
class SchemaRegistry:
    """Registry for contract schemas with evolution support."""
    schemas: dict[str, SchemaVersion] = field(default_factory=dict)
    validators: dict[str, Callable[[dict], bool]] = field(default_factory=dict)
    migrators: dict[tuple[str, str], Callable[[dict], dict]] = field(default_factory=dict)

    def register(self, contract_name: str, version: SchemaVersion, validator: Callable[[dict], bool] | None = None):
        """Register a contract schema."""
        self.schemas[contract_name] = version
        if validator:
            self.validators[contract_name] = validator

    def register_migrator(self, from_version: str, to_version: str, migrator: Callable[[dict], dict]):
        """Register a migration function between versions."""
        self.migrators[(from_version, to_version)] = migrator

    def get_version(self, contract_name: str) -> SchemaVersion | None:
        """Get schema version for a contract."""
        return self.schemas.get(contract_name)

    def validate(self, contract_name: str, data: dict) -> bool:
        """Validate data against contract schema."""
        validator = self.validators.get(contract_name)
        if validator:
            return validator(data)
        return True  # No validator = permissive

    def migrate(self, contract_name: str, data: dict, target_version: SchemaVersion) -> dict:
        """Migrate data to target version."""
        current_version = self.get_version(contract_name)
        if not current_version:
            return data

        from_key = (str(current_version), str(target_version))
        migrator = self.migrators.get(from_key)
        if migrator:
            return migrator(data)

        # Try transitive migration
        return self._migrate_transitive(contract_name, data, current_version, target_version)

    def _migrate_transitive(self, contract_name: str, data: dict, from_ver: SchemaVersion, to_ver: SchemaVersion) -> dict:
        """Attempt transitive migration through intermediate versions."""
        # For v1 freeze, we don't need complex migrations yet
        return data


# Global schema registry
SCHEMA_REGISTRY = SchemaRegistry()


def freeze_v1():
    """Freeze v1 contracts after vertical slice validation."""
    global V1_FROZEN
    V1_FROZEN = True


def is_v1_frozen() -> bool:
    """Check if v1 is frozen."""
    return V1_FROZEN


def assert_v1_not_frozen(operation: str):
    """Assert v1 is not frozen for a modifying operation."""
    if V1_FROZEN:
        raise RuntimeError(f"Cannot {operation}: v1 contracts are frozen")


# Boundary checking utilities
class BoundaryError(ValueError):
    """Raised when a contract boundary is violated."""
    pass


def check_field_bounds(obj: Any, field_name: str, min_val: Any = None, max_val: Any = None):
    """Check a field is within bounds."""
    value = getattr(obj, field_name, None)
    if value is None:
        raise BoundaryError(f"Field {field_name} is required")
    if min_val is not None and value < min_val:
        raise BoundaryError(f"Field {field_name}={value} below minimum {min_val}")
    if max_val is not None and value > max_val:
        raise BoundaryError(f"Field {field_name}={value} above maximum {max_val}")


def check_string_length(obj: Any, field_name: str, min_len: int = 0, max_len: int | None = None):
    """Check a string field length."""
    value = getattr(obj, field_name, "")
    if not isinstance(value, str):
        raise BoundaryError(f"Field {field_name} must be string")
    if len(value) < min_len:
        raise BoundaryError(f"Field {field_name} too short (min {min_len})")
    if max_len is not None and len(value) > max_len:
        raise BoundaryError(f"Field {field_name} too long (max {max_len})")


def check_enum_value(obj: Any, field_name: str, enum_class: type[Enum]):
    """Check a field has valid enum value."""
    value = getattr(obj, field_name, None)
    if value is None:
        raise BoundaryError(f"Field {field_name} is required")
    try:
        enum_class(value)
    except ValueError:
        valid = [e.value for e in enum_class]
        raise BoundaryError(f"Field {field_name}={value} not in valid values: {valid}")


def validate_contract_boundaries(contract_name: str, data: dict) -> list[str]:
    """Validate contract data against boundaries. Returns list of errors (empty = valid)."""
    errors = []

    # Common boundary checks per contract type
    if contract_name == "Run":
        if "sequence" in data:
            seq = data["sequence"]
            if not isinstance(seq, int) or seq < 0:
                errors.append("Run.sequence must be non-negative integer")
        if "schema_version" in data:
            ver = data["schema_version"]
            if not isinstance(ver, int) or ver != 1:
                errors.append("Run.schema_version must be 1")

    elif contract_name == "RunInput":
        if "text" in data:
            text = data["text"]
            if not isinstance(text, str) or len(text) > 100000:
                errors.append("RunInput.text too long (max 100000 chars)")
        for id_field in ["character_id", "session_id", "conversation_id", "profile_id"]:
            if id_field in data:
                val = data[id_field]
                if not isinstance(val, str) or not val or len(val) > 128:
                    errors.append(f"RunInput.{id_field} must be non-empty string <= 128 chars")

    elif contract_name == "Invocation":
        if "tool" in data:
            tool = data["tool"]
            if not isinstance(tool, str) or not tool or len(tool) > 128:
                errors.append("Invocation.tool must be non-empty string <= 128 chars")
        if "args" in data:
            args = data["args"]
            if not isinstance(args, dict):
                errors.append("Invocation.args must be dict")

    elif contract_name == "PolicyContext":
        for id_field in ["run_id", "character_id", "session_id"]:
            if id_field in data:
                val = data[id_field]
                if not isinstance(val, str) or not val or len(val) > 128:
                    errors.append(f"PolicyContext.{id_field} must be non-empty string <= 128 chars")

    elif contract_name == "Budget":
        if "max_turns" in data:
            turns = data["max_turns"]
            if not isinstance(turns, int) or turns < 1 or turns > 1000:
                errors.append("Budget.max_turns must be 1-1000")
        if "max_active_seconds" in data:
            secs = data["max_active_seconds"]
            if not isinstance(secs, int) or secs < 1 or secs > 86400:
                errors.append("Budget.max_active_seconds must be 1-86400")

    elif contract_name == "RunEvent":
        if "sequence" in data:
            seq = data["sequence"]
            if not isinstance(seq, int) or seq < 1:
                errors.append("RunEvent.sequence must be positive integer")
        if "status" in data:
            status = data["status"]
            if not isinstance(status, str) or not status:
                errors.append("RunEvent.status must be non-empty string")

    return errors


# Contract-specific boundary validators
def make_boundary_validator(contract_name: str) -> Callable[[dict], bool]:
    """Create a boundary validator for a contract."""
    def validator(data: dict) -> bool:
        errors = validate_contract_boundaries(contract_name, data)
        if errors:
            raise BoundaryError(f"{contract_name} boundary violation: {'; '.join(errors)}")
        return True
    return validator


# Register all contract validators
for contract in ["Run", "RunInput", "Invocation", "PolicyContext", "Budget", "RunEvent"]:
    SCHEMA_REGISTRY.register(
        contract,
        CONTRACT_SCHEMA_VERSION,
        make_boundary_validator(contract)
    )
