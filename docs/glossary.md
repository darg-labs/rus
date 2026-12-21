# Glossary

Definitions of key terms used throughout the RUS Runtime documentation.

---

## A

### Action (ROS)
A ROS 2 communication pattern for long-running tasks that provides goal submission, feedback during execution, and a final result. The runtime maps internal skills to ROS actions for interoperability.

### ASP (Answer Set Programming)
A declarative programming paradigm for solving combinatorial search problems. The runtime uses ASP (via Clingo) for constraint-satisfying planning where hard guarantees are required.

### Audit Log
Cryptographically signed log of security-relevant events including lifecycle transitions, skill invocations, authorization decisions, and model deployments.

---

## B

### Backend (Reasoning)
A reasoning engine that processes requests. The runtime supports three backend types: LLM, SLM, and ASP.

### Backpressure
Flow control mechanism where slow consumers signal producers to reduce rate. The internal bus uses backpressure to prevent memory exhaustion without blocking critical paths.

### Bridge (Topic)
The mechanism that connects internal topics to ROS topics, handling serialization, rate limiting, and QoS translation.

---

## C

### Cancel Token
A handle passed to components and skills that signals when execution should stop. Propagates from ROS action cancellation or internal plan executor decisions.

### Circuit Breaker
A stability pattern that temporarily stops requests to a failing backend. After a timeout, it allows test requests to check recovery.

### Compatibility Tests
Automated test suite that validates the runtime presents a valid ROS 2 interface indistinguishable from native ROS 2 nodes. Includes graph discovery, lifecycle, action, service, parameter, TF2, rosbag, and tooling tests. See `docs/testing.md`.

### Clingo
The ASP solver used by the runtime for constraint-based planning. Computes answer sets from logic programs.

### Cognitive Layer
The runtime layer responsible for reasoning, planning, and skill orchestration. Includes the model orchestrator, reasoning router, and plan executor.

### Component
The fundamental building block of the runtime. Implements the `Component` trait and runs on a specific executor. Examples: sensor processors, controllers, planners.

### Component Context
Object passed to component callbacks providing access to topics, parameters, skills, and logging.

---

## D

### DDS (Data Distribution Service)
The middleware underlying ROS 2 communication. Provides discovery, serialization, and QoS for distributed systems.

### Deadline
Maximum allowed duration for a callback. Monitored by the health system; violations trigger escalation.

### Domain Model (ASP)
A versioned set of ASP rules defining actions, preconditions, effects, and constraints for a specific problem domain (e.g., warehouse logistics).

### Dual Authorization
Security requirement for Critical-level skills where both an automated policy engine and a human operator must approve execution.

---

## E

### Episode
A recorded unit of experience for learning. Captures goal, context, candidate plans, chosen plan, outcome, and metrics.

### Executor
A thread pool that runs component callbacks. The runtime has separate executors for control, perception, cognitive, learning, and ROS bridge workloads.

### Executor Affinity
Declaration of which executor pool a component should run on. Set via the `Component::executor()` method.

### Experience Logger
Component that captures learning events (skill invocations, plan executions, operator feedback) for later analysis.

---

## F

### Facade (Topic)
A topic exposure pattern where an aggregated or downsampled view is published to ROS, separate from the high-rate internal data.

### Feedback (Skill/Action)
Progress updates emitted during skill execution. Mapped to ROS action feedback topics.

---

## G

### Goal (ROS Action)
The input submitted to start a ROS action. For skills, this is the JSON input matching the skill's schema.

### Governance File (SROS2)
XML file defining DDS security policies including access control rules for topics, services, and actions.

---

## H

### Health Monitor
Subsystem that tracks component status, deadline compliance, and failure counts. Triggers recovery actions when thresholds are exceeded.

### Hybrid Mode
Reasoning mode that combines LLM/SLM for problem understanding with ASP for constraint-satisfying plan generation.

---

## I

### Internal Bus
The in-process, zero-copy message passing system connecting components. Faster than DDS; not exposed to external nodes.

---

## L

### Learning Layer
Runtime layer responsible for capturing experience, building datasets, and deploying improved models.

### Lifecycle Node
A ROS 2 node that follows the managed lifecycle state machine: unconfigured → inactive → active → finalized. The runtime exposes lifecycle-compliant nodes.

### LLM (Large Language Model)
Remote AI model (e.g., Claude, GPT-4) used for natural language understanding and complex reasoning.

---

## M

### Manifest
Configuration declaring components, topic mappings, QoS profiles, and ROS exposure settings. Typically `robot.toml`.

### Message
A typed data structure that can be sent over topics. Must implement the `Message` trait.

### Model Orchestrator
Component that manages tool/skill availability for LLMs, enforces safety policies, and routes reasoning requests.

---

## P

### Plan
An ordered sequence of skill invocations with preconditions, postconditions, and constraints. Immutable once created; execution metadata stored separately.

### Plan Executor
Component that executes plans step-by-step, checking preconditions, invoking skills, and handling failures.

### Planning Problem
Structured representation of a planning task for ASP solving. Includes tasks, resources, constraints, and world state.

### Postcondition
A condition that should be true after a plan step completes. Checked by the plan executor.

### Precondition
A condition that must be true before a plan step can execute. Checked by the plan executor.

---

## Q

### QoS (Quality of Service)
DDS settings controlling reliability, durability, deadline, and other communication properties. The runtime translates between internal QoS and ROS QoS.

---

## R

### Reasoning Router
Component that selects the appropriate backend (LLM, SLM, ASP, or hybrid) for each reasoning request based on rules and learned policies.

### Request ID
Unique identifier propagated through all layers for tracing and debugging.

### ROS Bridge
The compatibility layer that mirrors internal entities to ROS, handling lifecycle, topics, services, actions, and parameters.

---

## S

### Safety Level
Classification of skill risk: ReadOnly, LowRisk, HighRisk, or Critical. Determines authorization requirements.

### Shadow Mode
Deployment mode where new models run in parallel with production, logging outputs without affecting behavior. Used for validation before promotion.

### Skill
A reusable task unit that can be invoked by the cognitive layer. Implements the `Skill` trait with schema, safety level, and execution logic.

### Skill Handle
Handle returned by `Skill::start()` for monitoring status, awaiting results, and requesting cancellation.

### Skill Schema
JSON Schema describing a skill's input parameters, output format, units, and examples.

### SLM (Small Language Model)
A locally-deployed, smaller AI model (e.g., Llama 3.2 3B) used for faster, privacy-preserving reasoning.

### SROS2
ROS 2 security extensions providing authentication, encryption, and access control via DDS security.

---

## T

### Topic (Internal)
A typed, named channel for message passing between components on the internal bus. Declared with `Topic<T>`.

### Topic (ROS)
A named channel on the ROS 2 graph. The runtime bridges selected internal topics to ROS topics.

---

## W

### Watchdog
Timer that monitors component liveness. Triggers failure handling if a component stops responding.

### World State
Snapshot of the current environment including entity states and relations. Used as context for planning.

---

## Z

### Zero-copy
Message passing where data is shared by reference rather than copied. The internal bus uses zero-copy for performance-critical paths.

### Zeroization
Security practice of overwriting sensitive memory (keys, secrets) with zeros before deallocation to prevent leakage.
