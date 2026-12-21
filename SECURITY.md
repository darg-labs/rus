# Security policy

rus is research software from Darg Labs. It is not certified for use on
robots that can hurt people or property, and the safety shield is only as
good as the model it is synthesised from (see
[What doesn't work yet](README.md#what-doesnt-work-yet)). We still want to
hear about security problems.

## Reporting a vulnerability

Please **do not open a public issue** for a security problem.

Report it privately through GitHub's private vulnerability reporting:
open the repository's **Security** tab and choose **Report a vulnerability**
(<https://github.com/darg-labs/rus/security/advisories/new>). Only the
maintainers can see the report.

Please include:

- the affected crate(s) and commit or version;
- what an attacker can do, and the conditions they need;
- steps or a minimal example that reproduces it;
- any fix or mitigation you suggest.

We aim to acknowledge a report within 7 days and to agree a disclosure date
with you once we understand the problem. We will credit you in the advisory
unless you ask us not to.

## Scope

In scope: the crates in this repository, in particular

- `rus-security` (SROS2 hooks, secret vault, dual authorisation, signed
  audit logs);
- `rus-logging` (secret redaction);
- `rus-reasoning` and `rus-neuroplan` (handling of LLM output, prompt
  injection that bypasses the solver checks, leaking API keys);
- `rus-rl` and `rus-skillworld` (a shield or step function that admits an
  action its own rules forbid);
- `rus-ros2` and the ROS 2 bridge;
- the CI workflows in `.github/`.

Out of scope: vulnerabilities in dependencies that are already public (report
them upstream; Dependabot tracks them here), and the absence of physical
safety guarantees, which the README already states.

## Supported versions

Only the latest commit on `main` is supported. There are no releases yet.
