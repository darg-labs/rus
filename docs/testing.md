# Testing Strategy

This document defines the testing approach for the RUS runtime, with particular emphasis on **ROS 2 compatibility testing** to ensure seamless integration with existing robotics stacks.

## Testing philosophy

The runtime must be a **drop-in replacement** for existing ROS 2 deployments. This means:

1. All ROS 2 tools must work unchanged (rviz, rosbag, ros2 cli, etc.)
2. Third-party nodes must not detect any difference
3. Existing launch files and configurations must remain valid
4. Standard ROS 2 patterns (lifecycle, actions, services) must behave identically

Compatibility is not optional—it is a **core requirement** validated by automated tests.

---

## Compatibility Tests

### Overview

Compatibility tests verify that the runtime presents a valid ROS 2 interface that is indistinguishable from native ROS 2 nodes.

```
┌─────────────────────────────────────────────────────────────┐
│                 Compatibility Test Suite                     │
├─────────────────────────────────────────────────────────────┤
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐         │
│  │   Graph     │  │  Lifecycle  │  │   Action    │         │
│  │   Tests     │  │   Tests     │  │   Tests     │         │
│  └─────────────┘  └─────────────┘  └─────────────┘         │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐         │
│  │  Service    │  │  Parameter  │  │    TF2      │         │
│  │   Tests     │  │   Tests     │  │   Tests     │         │
│  └─────────────┘  └─────────────┘  └─────────────┘         │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐         │
│  │   Rosbag    │  │    QoS      │  │  Tooling    │         │
│  │   Tests     │  │   Tests     │  │   Tests     │         │
│  └─────────────┘  └─────────────┘  └─────────────┘         │
└─────────────────────────────────────────────────────────────┘
```

### Graph compatibility tests

Verify the runtime appears correctly on the ROS graph.

| Test | Description | Validation |
|------|-------------|------------|
| `test_node_discovery` | Runtime node appears in `ros2 node list` | Node name matches config |
| `test_topic_discovery` | Exposed topics appear in `ros2 topic list` | All bridged topics visible |
| `test_service_discovery` | Services appear in `ros2 service list` | All mapped services visible |
| `test_action_discovery` | Actions appear in `ros2 action list` | All skill actions visible |
| `test_node_info` | `ros2 node info` returns correct data | Publishers, subscribers, services match |

```bash
# Example test execution
cargo test --package rus-compat-tests test_node_discovery
```

### Lifecycle compatibility tests

Verify lifecycle node behavior matches ROS 2 specification.

| Test | Description | Validation |
|------|-------------|------------|
| `test_lifecycle_states` | All states are reachable | unconfigured → inactive → active → finalized |
| `test_configure_transition` | Configure works correctly | State changes, callbacks fire |
| `test_activate_transition` | Activate works correctly | State changes, node becomes active |
| `test_deactivate_transition` | Deactivate works correctly | State changes, node becomes inactive |
| `test_cleanup_transition` | Cleanup works correctly | Returns to unconfigured |
| `test_shutdown_transition` | Shutdown works correctly | Node terminates cleanly |
| `test_error_handling` | Transition failures handled | Returns error code, state unchanged |
| `test_lifecycle_services` | Lifecycle services respond | get_state, change_state, get_available_states |

```bash
# Run all lifecycle tests
cargo test --package rus-compat-tests lifecycle::
```

### Action compatibility tests

Verify action server behavior matches ROS 2 action semantics.

| Test | Description | Validation |
|------|-------------|------------|
| `test_action_goal_accepted` | Goals are accepted | Goal handle returned |
| `test_action_goal_rejected` | Invalid goals rejected | Rejection response sent |
| `test_action_feedback` | Feedback published | Feedback messages match schema |
| `test_action_result` | Results returned | Result matches expected output |
| `test_action_cancel` | Cancellation works | Goal cancelled, status updated |
| `test_action_preempt` | New goal preempts old | Previous goal cancelled |
| `test_action_concurrent` | Multiple goals handled | Correct policy applied |
| `test_action_status_topic` | Status topic updates | Status changes published |

```bash
# Run action tests against navigate_to skill
cargo test --package rus-compat-tests action::navigate_to
```

### Service compatibility tests

Verify service behavior matches ROS 2 service semantics.

| Test | Description | Validation |
|------|-------------|------------|
| `test_service_call` | Synchronous calls work | Response returned |
| `test_service_async` | Async calls work | Future resolves |
| `test_service_timeout` | Timeouts handled | Error returned, no hang |
| `test_service_concurrent` | Concurrent calls work | All calls complete |
| `test_service_types` | Message types correct | Serialization matches |

### Parameter compatibility tests

Verify parameter server behavior matches ROS 2 parameter API.

| Test | Description | Validation |
|------|-------------|------------|
| `test_param_get` | `ros2 param get` works | Correct value returned |
| `test_param_set` | `ros2 param set` works | Value updated |
| `test_param_list` | `ros2 param list` works | All parameters listed |
| `test_param_describe` | `ros2 param describe` works | Type and description returned |
| `test_param_validation` | Invalid values rejected | Validation hooks fire |
| `test_param_callback` | Change callbacks fire | Callbacks invoked on update |

### TF2 compatibility tests

Verify transform broadcasting and listening.

| Test | Description | Validation |
|------|-------------|------------|
| `test_tf_broadcast` | Transforms published | Visible in tf tree |
| `test_tf_static` | Static transforms work | Published on `/tf_static` |
| `test_tf_lookup` | Transform lookup works | Correct transform returned |
| `test_tf_tree` | Tree structure correct | Parent/child relationships valid |
| `test_tf_timing` | Timestamps correct | Transforms queryable by time |

### Rosbag compatibility tests

Verify recording and playback work unchanged.

| Test | Description | Validation |
|------|-------------|------------|
| `test_rosbag_record` | `ros2 bag record` works | Bag file created with data |
| `test_rosbag_playback` | `ros2 bag play` works | Runtime receives messages |
| `test_rosbag_roundtrip` | Record then play back | Data integrity preserved |
| `test_rosbag_topics` | All topics recordable | No missing topics |

### QoS compatibility tests

Verify Quality of Service settings are respected.

| Test | Description | Validation |
|------|-------------|------------|
| `test_qos_reliable` | Reliable delivery works | No message loss |
| `test_qos_best_effort` | Best effort works | Messages delivered |
| `test_qos_durability` | Transient local works | Late subscribers get data |
| `test_qos_deadline` | Deadline QoS works | Violations detected |
| `test_qos_liveliness` | Liveliness works | Assertions published |
| `test_qos_mismatch` | Incompatible QoS handled | Connection refused gracefully |

### Tooling compatibility tests

Verify standard ROS 2 tools work correctly.

| Test | Description | Validation |
|------|-------------|------------|
| `test_rviz_visualization` | rviz displays data | Markers, paths visible |
| `test_rqt_graph` | rqt_graph shows nodes | Graph renders correctly |
| `test_rqt_console` | rqt_console receives logs | Log messages displayed |
| `test_ros2_topic_echo` | `ros2 topic echo` works | Messages printed |
| `test_ros2_topic_pub` | `ros2 topic pub` works | Runtime receives messages |
| `test_ros2_doctor` | `ros2 doctor` passes | No compatibility issues |

---

## Integration Tests

### Nav2 integration

Tests that verify compatibility with the Nav2 stack.

```bash
# Run Nav2 integration suite
cargo test --package rus-integration-tests nav2::
```

| Test | Description |
|------|-------------|
| `test_nav2_bringup` | Nav2 launches with runtime as controller |
| `test_nav2_navigate` | NavigateToPose action works |
| `test_nav2_waypoints` | FollowWaypoints action works |
| `test_nav2_costmap` | Costmap updates received |
| `test_nav2_recovery` | Recovery behaviors execute |

### MoveIt integration

Tests that verify compatibility with MoveIt 2.

| Test | Description |
|------|-------------|
| `test_moveit_planning` | Motion planning works |
| `test_moveit_execution` | Trajectory execution works |
| `test_moveit_collision` | Collision checking works |

---

## Unit Tests

Standard unit tests for internal components.

```bash
# Run all unit tests
cargo test --lib

# Run tests for specific module
cargo test --lib skills::
cargo test --lib executor::
cargo test --lib reasoning::
```

### Test organization

```
src/
├── component/
│   ├── mod.rs
│   └── tests.rs          # Unit tests for component module
├── skills/
│   ├── mod.rs
│   └── tests.rs          # Unit tests for skills module
└── ...

tests/
├── compat/               # Compatibility test suite
│   ├── graph_tests.rs
│   ├── lifecycle_tests.rs
│   ├── action_tests.rs
│   └── ...
├── integration/          # Integration tests
│   ├── nav2_tests.rs
│   └── moveit_tests.rs
└── benchmarks/           # Performance benchmarks
    └── ...
```

---

## Running Tests

### Prerequisites

```bash
# Source ROS 2
source /opt/ros/humble/setup.bash

# Build in test mode
cargo build --all-features
```

### Test commands

```bash
# All tests
cargo test

# Only compatibility tests
cargo test --package rus-compat-tests

# Only unit tests (no ROS required)
cargo test --lib

# With verbose output
cargo test -- --nocapture

# Specific test
cargo test test_lifecycle_states
```

### CI pipeline

Compatibility tests run on every PR:

```yaml
# .github/workflows/test.yml
jobs:
  compatibility:
    runs-on: ubuntu-22.04
    container:
      image: ros:humble
    steps:
      - uses: actions/checkout@v4
      - name: Build
        run: cargo build --all-features
      - name: Run compatibility tests
        run: cargo test --package rus-compat-tests
      - name: Run integration tests
        run: cargo test --package rus-integration-tests
```

---

## Test fixtures

### Mock ROS environment

For tests that need a ROS graph without full stack:

```rust
#[test]
fn test_with_mock_ros() {
    let fixture = RosTestFixture::new()
        .with_node("external_node")
        .with_topic("/sensor_data", "sensor_msgs/msg/LaserScan")
        .build();

    // Test runtime interaction with mock nodes
    let runtime = Runtime::new(test_config());
    runtime.start();

    assert!(fixture.node_visible("my_robot"));
}
```

### Recorded bags

Standard test bags for reproducibility:

```
tests/fixtures/bags/
├── nav2_simple_goal.db3      # Simple navigation goal
├── sensor_stream_10hz.db3    # 10Hz sensor stream
└── lifecycle_transitions.db3  # Lifecycle state changes
```

---

## Compatibility test checklist

Before any release, all compatibility tests must pass:

- [ ] Graph discovery tests pass
- [ ] Lifecycle tests pass
- [ ] Action tests pass
- [ ] Service tests pass
- [ ] Parameter tests pass
- [ ] TF2 tests pass
- [ ] Rosbag tests pass
- [ ] QoS tests pass
- [ ] Tooling tests pass
- [ ] Nav2 integration tests pass
- [ ] No regressions from previous release

---

## Adding new compatibility tests

When adding new ROS-exposed features:

1. Add compatibility tests **before** implementation
2. Verify tests fail initially (TDD)
3. Implement feature
4. Verify tests pass
5. Add to CI requirements

Template for new compatibility test:

```rust
#[test]
fn test_new_feature_ros_compatible() {
    // Setup: Create runtime with feature enabled
    let runtime = TestRuntime::new()
        .with_config(r#"
            [new_feature]
            enabled = true
        "#)
        .start();

    // Act: Use standard ROS 2 tooling
    let result = ros2_cli::call("ros2 <command>");

    // Assert: Behavior matches stock ROS 2
    assert_eq!(result, expected_ros2_behavior());
}
```

---

## Reporting compatibility issues

If you find a compatibility issue:

1. Check if a test exists for the behavior
2. If not, add a failing test that demonstrates the issue
3. Open an issue with:
   - ROS 2 distribution
   - Command or tool that fails
   - Expected vs actual behavior
   - Failing test case
