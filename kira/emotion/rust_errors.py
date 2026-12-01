"""Errors raised when the native Rust emotion runtime cannot complete an operation."""


class RustEmotionRuntimeError(RuntimeError):
    """Raised when a Rust-owned character lifecycle or operation fails closed."""
