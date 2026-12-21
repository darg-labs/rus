# Contributing to RUS Runtime

Thank you for your interest in contributing to the Rust ROS-Compatible Runtime. This document provides guidelines for contributing code, documentation, and bug reports.

## Code of conduct

Be respectful, inclusive, and constructive. We're building safety-critical robotics software; precision and clarity matter more than speed.

## Getting started

### Prerequisites

- Rust 1.89+ (install via [rustup](https://rustup.rs))
- ROS 2 Humble or Iron
- Git

### Setup

```bash
git clone https://github.com/darg-labs/rus.git
cd rus
cargo build
cargo test
```

### Running tests

```bash
# Unit tests
cargo test

# Integration tests (requires ROS 2)
source /opt/ros/humble/setup.bash
cargo test --features integration

# Specific test
cargo test test_skill_execution
```

## How to contribute

### Reporting bugs

1. Check existing issues to avoid duplicates
2. Use the bug report template
3. Include:
   - Runtime version (`rus-runtime --version`)
   - ROS 2 distribution
   - OS and version
   - Minimal reproduction steps
   - Relevant log output

### Suggesting features

1. Open a discussion first for major features
2. Describe the use case, not just the solution
3. Consider backward compatibility implications

### Submitting code

1. Fork the repository
2. Create a feature branch from `main`
3. Make your changes
4. Ensure tests pass
5. Submit a pull request

## Development workflow

### Branch naming

- `feature/description` - New features
- `fix/description` - Bug fixes
- `docs/description` - Documentation only
- `refactor/description` - Code refactoring

### Commit messages

Follow conventional commits:

```
type(scope): short description

Longer description if needed.

Fixes #123
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `chore`

Examples:
```
feat(skills): add timeout configuration per skill
fix(ros-bridge): handle reconnection after DDS restart
docs(api): document SkillHandle cancellation behavior
```

### Pull request checklist

- [ ] Code compiles without warnings (`cargo build`)
- [ ] All tests pass (`cargo test`)
- [ ] Code is formatted (`cargo fmt`)
- [ ] Lints pass (`cargo clippy`)
- [ ] New code has tests
- [ ] Documentation updated if needed
- [ ] CHANGELOG.md updated for user-facing changes

## Code style

### Rust conventions

- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- Use `rustfmt` with default settings
- Address all `clippy` warnings

### Naming

| Item | Convention | Example |
|------|------------|---------|
| Types | PascalCase | `SkillHandle` |
| Functions | snake_case | `execute_plan` |
| Constants | SCREAMING_SNAKE | `MAX_RETRIES` |
| Modules | snake_case | `skill_executor` |

### Documentation

- All public items must have doc comments
- Use `///` for item docs, `//!` for module docs
- Include examples for complex APIs:

```rust
/// Executes a skill and returns a handle for monitoring.
///
/// # Arguments
///
/// * `name` - The registered skill name
/// * `input` - JSON input matching the skill's schema
///
/// # Example
///
/// ```
/// let handle = manager.invoke("navigate_to", json!({"x": 1.0, "y": 2.0})).await?;
/// let result = handle.result().await?;
/// ```
pub async fn invoke(&self, name: &str, input: Value) -> Result<SkillHandle, SkillError>
```

### Error handling

- Use `Result<T, E>` for fallible operations
- Define specific error types per module
- Use `thiserror` for error definitions
- Avoid `.unwrap()` and `.expect()` in library code

### Testing

- Unit tests go in the same file: `#[cfg(test)] mod tests { ... }`
- Integration tests go in `tests/`
- Use descriptive test names: `test_skill_cancellation_propagates_to_component`
- Test error cases, not just happy paths

## Architecture decisions

Major changes should follow this process:

1. Open a discussion or issue describing the problem
2. Propose solutions with trade-offs
3. Get consensus from maintainers
4. Document the decision in `docs/decisions/` (ADR format)
5. Implement

## Documentation contributions

Documentation is as important as code. To contribute docs:

1. Follow the existing style in `docs/`
2. Use clear, concise language
3. Include code examples where helpful
4. Test any commands or code snippets

### Building docs locally

```bash
# Generate API docs
cargo doc --open

# Preview markdown (requires mdbook)
cd docs
mdbook serve
```

## Review process

1. All PRs require at least one approval
2. CI must pass (tests, formatting, lints)
3. Maintainers may request changes
4. Squash merge is preferred for clean history

### Review criteria

- Correctness: Does it work as intended?
- Safety: Could it cause runtime failures?
- Performance: Are there obvious inefficiencies?
- Maintainability: Is the code clear and well-structured?
- Testing: Are edge cases covered?

## Release process

Releases follow semantic versioning:

- **Major**: Breaking API changes
- **Minor**: New features, backward compatible
- **Patch**: Bug fixes only

Contributors don't need to update version numbers; maintainers handle releases.

## Getting help

- **Questions**: Open a discussion
- **Bugs**: Open an issue
- **Security issues**: report privately as described in [`SECURITY.md`](SECURITY.md) (do not open public issues)

## License

By contributing, you agree that your contributions will be licensed under the same license as the project (see LICENSE file).
