# Security and Hardening Plan

Security requirements drive the runtime design as much as performance. This document lists the concrete mechanisms that keep the single binary trustworthy on ROS networks.

## Identity & transport security

- **SROS2/DDS security**: the runtime generates or loads DDS governance and permissions files and presents them during context initialization. All ROS entities emitted by the process share the same root identity unless a component explicitly requires a child identity.
- **Key provisioning**: keys and signed policy files are stored in an encrypted volume on the robot. Provisioning is handled through a secure bootstrap service that authenticates the hardware and ships short-lived certificates.
- **Rotation**: certificates include expiration metadata. The runtime exposes a management API to rotate credentials without downtime; DDS contexts are reloaded in-place and old sessions are drained.

## Secret management inside the binary

- Secrets are never logged. The tracing layer has compile-time guards to redact sensitive strings.
- Memory containing private keys is pinned and zeroized when reloaded.
- Components access secrets through a capability interface so only the ROS compatibility layer can read DDS credentials.

## Skill and model guardrails

- Skills declare a `SafetyLevel` (`ReadOnly`, `LowRisk`, `HighRisk`, `Critical`). The model orchestrator filters tool availability based on operator policy, robot mode, or remote authorization.
- High-risk skills optionally require dual authorization (operator approval plus policy engine) before execution.
- Output validation enforces JSON schema compliance on every plan step/action and rejects malformed or out-of-policy tool calls.

## Network and process isolation

- The ROS compatibility layer runs in its own async executor pool; failure or compromise cannot stall internal control loops.
- Optional sandboxing can confine third-party plugins (e.g., WASM components) with capability-limited access to the bus.

## Audit logging

- All lifecycle transitions, skill invocations, plan approvals, and model loads are logged with signatures so tampering is detectable.
- Logs can be mirrored to a fleet backend over mutually authenticated channels.

Following these practices ensures that the runtime addresses the security pain points that motivated the project while remaining compatible with standard ROS deployments.
