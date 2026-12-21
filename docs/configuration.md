# Configuration Reference

The runtime is configured through a TOML file (typically `robot.toml`). This document describes all available settings.

## File location

The runtime searches for configuration in the following order:

1. Path specified via `--config` argument
2. `./robot.toml` in the current directory
3. `/etc/rus/robot.toml` (system-wide)

## Complete schema

```toml
#===============================================================================
# Runtime Settings
#===============================================================================

[runtime]
# Human-readable name, used as ROS node name
name = "my_robot"

# ROS 2 domain ID (0-232)
ros_domain_id = 0

# Log level: trace, debug, info, warn, error
log_level = "info"

# Enable structured JSON logging for fleet backends
structured_logs = false

# Path to audit log output
audit_log_path = "/var/log/rus/audit.log"

#===============================================================================
# Executor Configuration
#===============================================================================

[executors]
# Number of threads for the control executor (high priority)
control_threads = 2

# Number of threads for the perception executor (medium priority)
perception_threads = 4

# Number of threads for the cognitive executor (normal priority)
cognitive_threads = 2

# Number of threads for the learning executor (low priority)
learning_threads = 1

# Enable deadline monitoring
enable_deadlines = true

# Default deadline for control callbacks (microseconds)
control_deadline_us = 1000

# Default deadline for perception callbacks (microseconds)
perception_deadline_us = 10000

#===============================================================================
# Component Registration
#===============================================================================

[components]
# List of component modules to load
# Each component must implement the Component trait
load = [
    "perception::lidar_processor",
    "control::motion_controller",
    "planning::local_planner",
]

# Component-specific configuration
[components.lidar_processor]
input_topic = "scan"
output_topic = "filtered_scan"
filter_range_min = 0.1
filter_range_max = 30.0

[components.motion_controller]
max_linear_velocity = 1.5
max_angular_velocity = 1.0
control_frequency_hz = 50

#===============================================================================
# ROS Bridge Configuration
#===============================================================================

[ros_bridge]
# Expose lifecycle node interface
expose_lifecycle = true

# Expose parameter server
expose_parameters = true

# Topic bridging mode: "selective" | "all" | "none"
topic_mode = "selective"

# Rate limiting for bridged topics (messages per second, 0 = unlimited)
default_rate_limit = 0

# QoS profile for bridged publishers: "sensor_data" | "parameters" | "services" | "default"
default_qos = "default"

#===============================================================================
# Topic Exposure
#===============================================================================

[[ros_bridge.topics]]
internal = "filtered_scan"
ros = "/robot/scan"
direction = "publish"          # "publish" | "subscribe" | "bidirectional"
rate_limit = 30
qos = "sensor_data"

[[ros_bridge.topics]]
internal = "cmd_vel"
ros = "/robot/cmd_vel"
direction = "subscribe"
qos = "default"

#===============================================================================
# Skills Configuration
#===============================================================================

[skills]
# Enable built-in skills for testing
enable_builtins = ["echo", "wait", "log"]

# Path to custom skill modules
skill_paths = ["./skills"]

# Default timeout for skill execution (seconds)
default_timeout_s = 300

# Require dual authorization for Critical skills
require_dual_auth_for_critical = true

#===============================================================================
# Reasoning Router Configuration
#===============================================================================

[reasoning]
# Default reasoning mode: "chat" | "plan" | "hybrid"
default_mode = "hybrid"

# SLM backend configuration
[reasoning.slm]
enabled = true
endpoint = "http://localhost:8080/v1"
model = "llama-3.2-3b"
timeout_ms = 5000
confidence_threshold = 0.7

# LLM backend configuration
[reasoning.llm]
enabled = true
endpoint = "https://api.anthropic.com/v1"
model = "claude-sonnet-4-20250514"
timeout_ms = 30000
# API key loaded from environment: RUS_LLM_API_KEY

# ASP backend configuration
[reasoning.asp]
enabled = true
solver = "clingo"
solver_path = "/usr/bin/clingo"
timeout_ms = 10000
domain_paths = ["./domains"]

#===============================================================================
# Learning Configuration
#===============================================================================

[learning]
# Enable experience logging
enabled = true

# Path to episode storage
storage_path = "/var/lib/rus/episodes"

# Rolling window size (number of episodes to retain)
max_episodes = 10000

# Maximum storage size in MB
max_storage_mb = 1024

# Enable compression for stored episodes
compress = true

# Encrypt episodes at rest
encrypt_at_rest = false

# Fleet backend for episode streaming
[learning.fleet_backend]
enabled = false
endpoint = "https://fleet.example.com/ingest"
# API key loaded from environment: RUS_FLEET_API_KEY
batch_size = 100
upload_interval_s = 300

#===============================================================================
# Security Configuration
#===============================================================================

[security]
# Enable SROS2/DDS security
sros2_enabled = false

# Path to security keystore
keystore_path = "/etc/rus/security"

# Certificate rotation interval (hours)
cert_rotation_hours = 168

# Enable audit logging with signatures
signed_audit_logs = true

# Operator authorization endpoint (for dual-auth flows)
auth_endpoint = ""

#===============================================================================
# Health Monitoring
#===============================================================================

[health]
# Enable component health monitoring
enabled = true

# Watchdog timeout (milliseconds)
watchdog_timeout_ms = 5000

# Maximum consecutive deadline misses before restart
max_deadline_misses = 3

# Action on component failure: "restart" | "safe_state" | "shutdown"
failure_action = "restart"

# Maximum restart attempts before escalation
max_restart_attempts = 3

# Publish diagnostics to ROS
publish_diagnostics = true
diagnostics_rate_hz = 1.0
```

## Environment variables

Sensitive values should be provided via environment variables:

| Variable | Description |
|----------|-------------|
| `RUS_LLM_API_KEY` | API key for LLM backend |
| `RUS_FLEET_API_KEY` | API key for fleet backend |
| `RUS_KEYSTORE_PASSWORD` | Password for encrypted keystore |
| `ROS_DOMAIN_ID` | Overrides `runtime.ros_domain_id` |

## Configuration validation

The runtime validates configuration at startup. Common validation errors:

| Error | Cause |
|-------|-------|
| `unknown component` | Component in `load` list not found |
| `invalid qos profile` | QoS name not one of the defined profiles |
| `missing required field` | Required field not specified |
| `executor threads must be > 0` | Thread count set to zero |
| `domain_id out of range` | ROS domain ID not in 0-232 |

## Overriding at runtime

Some settings can be overridden via command-line:

```bash
rus-runtime --config robot.toml \
  --log-level debug \
  --ros-domain-id 5
```

See `rus-runtime --help` for all available flags.

## Configuration reloading

The runtime supports hot-reloading for select settings:

- **Hot-reloadable**: `log_level`, `reasoning.*` endpoints, `learning.fleet_backend.*`
- **Requires restart**: `executors.*`, `components.*`, `security.*`

Trigger a reload:

```bash
ros2 service call /my_robot/reload_config std_srvs/srv/Trigger
```
