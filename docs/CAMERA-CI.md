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
  The result must contain at least 100 passes and no failures or skips.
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

Use an Apple silicon Mac, Xcode at its usual application path, an iOS runtime
with iPhone 17 support, Git, Rust 1.89 or later, an installed Mini Build Queue
and GitHub CLI authenticated as the repository owner with commit status access.
Use this repository's canonical HTTPS origin and a private state directory
outside every checkout. Review and commit the controller, helper, shell and
workflow together before installation.

The [Rust crate](../ci/camera/) has two executables. The controller verifies
admission, exports tracked Git blobs, submits work and reports results. The
helper reads simulator inventory, checks that missing movies provide only an
identifier and position, and enforces the camera test count. It also verifies
the current detector, Lead and spin receipts before copying private model
files. Only approved model fields, fixtures and voice prompts enter the
bundle. Local jobs receive
a copy of the installed helper and temporary home and scratch directories.
They do not need a Cargo cache. Mini Build Queue is a separate shared service
with its own runtime dependencies, including Python.

Ordinary Xcode builds use Cargo from rustup, Homebrew or a configured
`DIMPLE_RUST_HOME` containing `cargo` and `rustup`. The stage script locates
the crate relative to its own checkout. To use the already reviewed helper,
set `DIMPLE_CI_TOOLS` to its absolute executable path.

Run offline fixtures without GitHub credentials, Xcode, a simulator or a live
installation. On the shared mini wrap the outer build once with Mini Build
Queue. If already in a queue job, run Cargo directly.

```sh
cargo fmt --manifest-path ci/camera/Cargo.toml -- --check
mbq run --project Dimple --agent CameraTests --label "Camera controller fixtures" -- \
  cargo test --locked -j2 --manifest-path ci/camera/Cargo.toml
```

For a new installation, choose an empty owner-only state directory. The
installer builds binaries from the committed Git objects in an isolated
directory, retains each version under `bin/<commit>`, and replaces only the
recognized pre-push hook in the common Git directory. The worktree can change
without changing the installed controller. The installer refuses custom Git
hook paths, unrelated hooks, unsafe symlinks, changed configuration, live
controller locks, pending queue files, surviving job folders and active
camera work in Mini Build Queue.

```sh
mbq run --project Dimple --agent CameraInstall --label "Install reviewed camera controller" -- \
  cargo run --locked -j2 --manifest-path ci/camera/Cargo.toml --bin dimple-camera-ci -- \
  install --state "$CAMERA_STATE" --mbq "$(command -v mbq)"
```

To upgrade the prior installation, keep exactly the existing state and queue
paths, let outstanding work finish, and append `--migrate` to the installer
arguments. That switch recognizes only the exact previous hook and pinned
controller bytes. The old source, configuration, completed logs and prior
binary versions remain in place. No retired source file is executed by the new
controller. The live hook is switched atomically after an idle check. Do not
push from another checkout during this switch. Use the printed commit ID as
`INSTALLED_SHA`. A checkout without the new camera workflow should continue
using hosted validation. The common hook checks each proposed Git tree
independently. An older worktree without all native workflow markers skips
local submission and uses its hosted route. No separate hook is needed for
linked worktrees.

Before an upgrade, record the previous controller revision and preserve a
private copy of the recognized common hook outside the checkout. Verify the
new hook points to the printed revision, both installed executables are
present and the helper accepts a synthetic passing summary. For rollback,
wait for all camera work to finish and verify the current hook still matches
the installed revision. Restore the previous copy by an atomic rename in the
same hooks directory. Keep prior binaries, state, pending requests and logs.

**Trust boundary.** A locally committed feature branch pushed to the canonical
origin can run native tests as the developer. Only push trusted local changes.
The installer and controller provide isolation of job files and credentials,
but cannot sandbox untrusted code. The Mini never fetches or executes a
remote submission. It checks the remote branch within 30 seconds, publishes
a [commit status](https://docs.github.com/en/rest/commits/statuses), and
exports an immutable subset of the locally available Git tree. Symlinks
and submodules are rejected. A tag, fork, fetch or checkout alone cannot
start work. Review [GitHub's self-hosted runner guidance](https://docs.github.com/en/actions/reference/security/secure-use#hardening-for-self-hosted-runners)
before changing the trust model.

## Operation and recovery

Use `mbq status` to inspect the queue and the first 12 characters of the
revision. The private state directory holds `controller.log`, one log per
commit and the pending requests, running markers and saved results.
After a restart, the next eligible push resumes recovery. To recover manually
run the installed controller with its recorded revision.

```sh
"$CAMERA_STATE/bin/$INSTALLED_SHA/dimple-camera-ci" drain
```

A superseded job or a 35-minute timeout, including queue time, sends a
termination request to Mini Build Queue. The queue handles its process group.
On interruption the controller waits until a matching queued, held, running
or stopping job is gone before cleaning only its simulator and workspace.
It reports interruption as an error. If publication fails, the saved result
is retried without executing the tests again. Avoid deleting pending files
or changing the hook while these jobs exist.

Manual workflow dispatch runs hosted validation independently. If the Mini
is unavailable before admission, hosted validation remains available.
A failure after admission must be resolved on a new reviewed revision.
To retire the integration, let jobs finish and remove only the matching
pre-push hook. Preserve all other hooks and local logs.
