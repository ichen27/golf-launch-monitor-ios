# Camera validation

The required `test` job runs on GitHub-hosted Ubuntu. Camera checks also need the
iOS SDK, Swift compiler and simulator. A hosted Apple silicon job can wait for a
Mac and expire without executing a test. For trusted development pushes, the
maintainer's Mac can run the same suite through [Mini Build Queue](https://github.com/ichen27/mini-build-queue).
Contributors do not need this integration.

## Reading the checks

- **Camera / Mini** reports the local result for one full commit SHA. The status
  stays pending while the queue is busy. The build uses two compiler workers,
  a fresh simulator, a temporary test host and no signing or private player.
  The result must contain at least 37 passes and no failures or skips.
- **Camera validation source** runs on Ubuntu. For a same-repository PR it
  waits up to a minute for an owner-published status on its head. A different
  proposed merge tree still requires a hosted camera run. A pending
  result has 40 minutes to finish. Failure, cancellation, missing results
  after admission and timeouts fail this check. An identical merge tree can
  reuse the passing result of its second parent. Other main pushes run on macOS.
- **Camera setup (hosted)** runs for forks, manual dispatch and revisions without
  local admission. It is skipped after a verified local pass. Always check the
  result of the validation job before merging. A skipped macOS job alone proves
  nothing about the tests.

The suite uses synthetic surfaces. It covers device SDK type checks, geometry,
metadata, navigation and camera handoff. Physical tracking and height accuracy
need [device checks](../iOS/README.md).

## Maintainer setup

Use an Apple silicon Mac with Xcode at its standard application path, an iOS
runtime supporting iPhone 17, Homebrew Python 3.13, an installed Mini Build Queue
and GitHub CLI authenticated as the repository owner with commit status access.
Use the canonical HTTPS origin in this repository. Use a private state directory
outside all checkouts. Run the installer from a reviewed commit.

```sh
python3.13 -I ci/install_camera_mini.py --state "$CAMERA_STATE" --mbq "$(command -v mbq)"
launchctl print "gui/$(id -u)/com.chenagent.dimple-camera-ci"
```

The installer pins the controller from HEAD outside the worktree, installs a
shared Git pre-push hook and registers a login agent. An existing unrelated hook
or launch definition stops installation. Repeat from a reviewed update when the
queue is idle. No GitHub runner is registered on the workstation.

**Trust boundary.** Only commit and push code locally that you trust to run as
your development user. Pushing a newly created local commit to a feature branch
on origin admits the commit for native tests. A fork, fetch, tag, remote update
or checkout alone cannot submit a job. GitHub only confirms the remote branch
within 30 seconds of the push request and receives a [commit status](https://docs.github.com/en/rest/commits/statuses).
The host never accepts a command or downloads test code from a PR. It exports
tracked test inputs from the local commit and supplies a fresh environment with
a temporary home and no inherited GitHub credentials. This is ordinary local
development with a disposable workspace, **not a security sandbox**. Never use
this checkout to admit untrusted contributions. See
[GitHub's guidance for public repositories](https://docs.github.com/en/actions/reference/security/secure-use#hardening-for-self-hosted-runners).

## Operation and recovery

Use `mbq status` to check the build slot and the first 12 characters of the SHA.
Inspect `~/Library/Logs/com.chenagent.dimple-camera-ci.log` and the private per-commit log in the state directory.
A newer push supersedes an unfinished job. Cancel with `mbq cancel ID` when
necessary. The controller requests cancellation after 35 minutes including wait
time. The queue handles the job's process group. An interrupted controller
checks for surviving work before removing its own simulator and workspace.
It reports an error instead of guessing success. Publication retries use the
saved result. Check disk space and rotate old local logs periodically.

A missing Mac before admission leaves hosted validation available. After a
failure, inspect the evidence, correct the cause and push a new reviewed
revision. Manual workflow dispatch runs the hosted suite independently.
To retire the integration, let jobs finish, unload the launch agent with
`launchctl bootout "gui/$(id -u)/com.chenagent.dimple-camera-ci"`, then remove
only its matching plist and pre-push hook. Keep any other hooks and local logs.
