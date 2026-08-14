# DJB Scheduled .NET Framework Runner Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Deliver a .NET Framework 4.8 console Runner that Windows Task Scheduler launches to claim one conversion job from the .NET 10 Web API, run the existing generic converter, heartbeat safely, and return an auditable manifest.

**Architecture:** The Runner has no MariaDB dependency and no project-specific normal rule. It reads local non-secret options, obtains its bearer token only from an environment variable, claims an immutable job through the internal API, creates an isolated work directory, invokes the Rust converter with the supplied JSON, hashes output artifacts, and reports completion or failure with the lease token. A Task Scheduler script registers a single-run invocation; database leases—not scheduler timing—prevent double work.

**Tech Stack:** .NET Framework 4.8 SDK-style console project, System.Net.Http, System.Runtime.Serialization.Json, System.Diagnostics.Process, SHA-256, Windows Task Scheduler PowerShell cmdlets, MSTest.

## Global Constraints

- Target net48 exactly; do not make the Runner a .NET 10 dependency or a MariaDB client.
- The Runner uses only the internal Web API contract from the Registry Web plan: claim, heartbeat, complete, and fail.
- Read Runner bearer token from a named process environment variable; never place a token, connection string, or password in JSON, logs, command arguments, or a Scheduled Task definition.
- A storage locator is not a raw path. Resolve only source, work, and artifact schemes through configured allowlisted roots; reject traversal and rooted caller paths.
- Invoke the converter as a child process with ArgumentList-equivalent escaping; never compose a shell command string.
- Use one job per Runner invocation. Exit 0 for no work or completed work, exit 1 for a reported job failure, and exit 2 for local configuration or API protocol failure.
- Retain failed work directories for diagnosis; delete only completed temporary work data after artifact hashes are accepted by the API.
- Update history.md after the runner is verified. Do not add generated work folders, logs, or local settings to Git.

---

## File Structure

- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/Djb.ObjectRegistry.Runner.csproj — net48 console project.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/Program.cs — --once entry point and exit-code boundary.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/RunnerSettings.cs — DataContract JSON file model and validator.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/WorkerApiClient.cs — token-auth HTTP client and DTO serialization.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/StorageLocatorResolver.cs — allowlisted locator to filesystem mapping.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/ConverterProcessExecutor.cs — direct child-process invocation and stdout/stderr capture.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/ArtifactManifestBuilder.cs — bounded SHA-256 manifest.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Runner/runner.settings.example.json — non-secret configuration sample.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Runner.Tests/Djb.ObjectRegistry.Runner.Tests.csproj — net48 MSTest project.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Runner.Tests/RunnerSettingsTests.cs — validation tests.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Runner.Tests/RunnerWorkflowTests.cs — fake HTTP and fake converter tests.
- Create: apps/Djb.ObjectRegistry/deploy/Register-DjbConversionRunner.ps1 — task registration script.
- Create: apps/Djb.ObjectRegistry/deploy/Test-DjbConversionRunner.ps1 — local one-job smoke wrapper.
- Modify: apps/Djb.ObjectRegistry/Djb.ObjectRegistry.sln — includes Runner and Runner.Tests.
- Modify: README.md, history.md — operation and deployment evidence.

### Task 1: Scaffold a net48 console Runner and validate non-secret settings

**Files:**
- Create: Runner csproj, Program.cs, RunnerSettings.cs, runner.settings.example.json, Runner.Tests csproj, RunnerSettingsTests.cs.
- Modify: Djb.ObjectRegistry.sln.

**Interfaces:**
- Produces RunnerSettings.Load(path) -> RunnerSettings.
- Produces RunnerSettings.Validate() -> void.
- Supports --once --config <path> and returns 2 when configuration is invalid.

- [ ] **Step 1: Create projects and add them to the solution**

Run:

~~~powershell
dotnet new console --framework net48 --name Djb.ObjectRegistry.Runner --output apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner
dotnet new mstest --framework net48 --name Djb.ObjectRegistry.Runner.Tests --output apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests
dotnet add apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj reference apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner\Djb.ObjectRegistry.Runner.csproj
dotnet sln apps\Djb.ObjectRegistry\Djb.ObjectRegistry.sln add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner\Djb.ObjectRegistry.Runner.csproj apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj
~~~

Set TargetFramework to net48, OutputType to Exe, ImplicitUsings to disable, Nullable to disable, and LangVersion to latest. Add no database or ORM package.

- [ ] **Step 2: Write failing settings tests**

Create RunnerSettingsTests.cs:

~~~csharp
[TestClass]
public sealed class RunnerSettingsTests
{
    [TestMethod]
    public void Settings_require_https_api_worker_token_variable_converter_and_allowlisted_roots()
    {
        var settings = RunnerSettings.FromJson(@"{
          ""api_base_uri"": ""https://registry.internal/"",
          ""worker_id"": ""tamkang-worker-01"",
          ""token_environment_variable"": ""DJB_RUNNER_API_TOKEN"",
          ""converter_executable"": ""C:\\tools\\ifc_to_3dtiles.exe"",
          ""working_root"": ""C:\\djb-work"",
          ""locator_roots"": {
            ""source"": ""\\\\fileserver\\djb-source"",
            ""artifact"": ""\\\\fileserver\\djb-artifacts"",
            ""work"": ""C:\\djb-work""
          }
        }");

        settings.Validate();
        Assert.ThrowsException<InvalidOperationException>(() =>
            RunnerSettings.FromJson(@"{ ""api_base_uri"": ""http://not-https/"" }").Validate());
    }
}
~~~

- [ ] **Step 3: Run the test to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --no-restore
~~~

Expected: failure because RunnerSettings does not exist.

- [ ] **Step 4: Implement settings and entry-point validation**

Use DataContractJsonSerializer so net48 has no JSON package requirement. The DataContract properties are api_base_uri, worker_id, token_environment_variable, converter_executable, working_root, locator_roots, lease_seconds, and heartbeat_seconds. Validate HTTPS for non-loopback API hosts, nonempty worker and token-variable names, an existing converter executable, a positive lease between 60 and 3600 seconds, a heartbeat less than the lease, and all three locator roots.

runner.settings.example.json contains only placeholder roots and no secret:

~~~json
{
  "api_base_uri": "https://registry.example.internal/",
  "worker_id": "djb-converter-01",
  "token_environment_variable": "DJB_RUNNER_API_TOKEN",
  "converter_executable": "C:\\Program Files\\DjbConverter\\ifc_to_3dtiles.exe",
  "working_root": "D:\\DjbRunnerWork",
  "lease_seconds": 900,
  "heartbeat_seconds": 120,
  "locator_roots": {
    "source": "\\\\fileserver\\djb-source",
    "artifact": "\\\\fileserver\\djb-artifacts",
    "work": "D:\\DjbRunnerWork"
  }
}
~~~

Program accepts exactly --once and --config. On malformed arguments or settings failure, write a redacted message to stderr and return 2.

- [ ] **Step 5: Run tests and commit**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests apps\Djb.ObjectRegistry\Djb.ObjectRegistry.sln
git commit -m "feat: scaffold net48 conversion runner"
~~~

Expected: settings test PASS.

### Task 2: Implement the internal Web API client and locator boundary

**Files:**
- Create: WorkerApiClient.cs
- Create: StorageLocatorResolver.cs
- Modify: RunnerWorkflowTests.cs

**Interfaces:**
- WorkerApiClient.TryClaimAsync(workerId, leaseSeconds) returns null on HTTP 204 and ClaimedConversionJob on HTTP 200.
- WorkerApiClient.HeartbeatAsync, CompleteAsync, and FailAsync require job ID plus lease token.
- StorageLocatorResolver.Resolve(locator) returns a canonical path under the configured root or throws.

- [ ] **Step 1: Write failing protocol and traversal tests**

Create a fake HttpMessageHandler and add this test:

~~~csharp
[TestMethod]
public async Task Claim_reads_immutable_job_without_database_access()
{
    using (var client = FakeWorkerApiClient.ForJson(HttpStatusCode.OK, @"{
      ""job_id"": ""f9bf1f41-66c7-4c24-bfe3-3e3bd90a1a08"",
      ""run_id"": ""cf15e806-6771-4b51-8c73-059b2439f26a"",
      ""lease_token"": ""0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"",
      ""lease_seconds"": 900,
      ""input_locator"": ""source:///monitoring/DJB-M-SU-監測.ifc"",
      ""output_locator"": ""artifact:///runs/f9bf1f41"",
      ""source_epsg"": 3826,
      ""normal_overrides_json"": ""{\""schema_version\"":1,\""default_profile\"":\""flat\"",\""overrides\"":[]}""
    }"))
    {
        var job = await client.TryClaimAsync("worker-a", 900, CancellationToken.None);
        Assert.IsNotNull(job);
        Assert.AreEqual("source:///monitoring/DJB-M-SU-監測.ifc", job.InputLocator);
    }
}

[TestMethod]
public void Locator_rejects_parent_escape_and_unknown_scheme()
{
    var resolver = new StorageLocatorResolver(TestSettings.LocatorRoots);
    Assert.ThrowsException<InvalidOperationException>(() => resolver.Resolve("source:///../secret.ifc"));
    Assert.ThrowsException<InvalidOperationException>(() => resolver.Resolve("file://C:/secret.ifc"));
}
~~~

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Protocol
~~~

Expected: failure because API client and locator resolver do not exist.

- [ ] **Step 3: Implement the protocol**

WorkerApiClient uses one HttpClient with BaseAddress from RunnerSettings. Set Authorization to Bearer <environment token> for every call and set Accept to application/json. It sends:

~~~text
POST /api/internal/v1/workers/{workerId}/jobs/claim    { "lease_seconds": 900 }
POST /api/internal/v1/jobs/{jobId}/heartbeat           { "run_id": "...", "lease_token": "..." }
POST /api/internal/v1/jobs/{jobId}/complete            { "run_id": "...", "lease_token": "...", "exit_code": 0, "artifacts": [...] }
POST /api/internal/v1/jobs/{jobId}/fail                { "run_id": "...", "lease_token": "...", "exit_code": 1, "error_summary": "..." }
~~~

Treat only 204 as no work. Treat a non-2xx response as an ApiProtocolException containing status code and a 4 KiB maximum response excerpt. Do not include Authorization in exceptions.

StorageLocatorResolver parses only URI schemes source, artifact, and work. Reject authority, query, fragment, empty segments, dot segments, and a canonical resolved path that does not start with the mapped root using ordinal-ignore-case comparison.

- [ ] **Step 4: Run tests and commit**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Protocol
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests
git commit -m "feat: add runner worker API client"
~~~

Expected: HTTP 204, valid claim, non-2xx, and traversal tests pass.

### Task 3: Execute the converter and construct an artifact manifest

**Files:**
- Create: ConverterProcessExecutor.cs
- Create: ArtifactManifestBuilder.cs
- Modify: RunnerWorkflowTests.cs

**Interfaces:**
- ConverterProcessExecutor.ExecuteAsync(request, CancellationToken) returns ConverterExecutionResult with exit code, bounded stdout, bounded stderr, and elapsed time.
- ArtifactManifestBuilder.Build(root) returns sorted ArtifactManifestEntry values with relative path, size bytes, and SHA-256.

- [ ] **Step 1: Write failing execution and manifest tests**

Add these tests:

~~~csharp
[TestMethod]
public async Task Converter_execution_passes_only_known_arguments()
{
    var executor = new ConverterProcessExecutor(new FakeProcessLauncher(0, "done", ""));
    var result = await executor.ExecuteAsync(new ConverterExecutionRequest(
        @"C:\tools\ifc_to_3dtiles.exe", @"C:\in\a.ifc", @"C:\out",
        3826, @"C:\work\normal-overrides.json"), CancellationToken.None);

    CollectionAssert.Contains(result.Arguments, "--normal-overrides");
    CollectionAssert.DoesNotContain(result.Arguments, "cmd.exe");
    Assert.AreEqual(0, result.ExitCode);
}

[TestMethod]
public void Manifest_is_sorted_and_uses_relative_paths()
{
    var manifest = ArtifactManifestBuilder.Build(TestFiles.CreateArtifactTree());
    Assert.AreEqual("tileset_hybrid.json", manifest.Entries[0].RelativePath);
    Assert.IsTrue(manifest.Entries.All(x => x.Sha256.Length == 64));
}
~~~

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Converter
~~~

Expected: failure because executor and manifest builder do not exist.

- [ ] **Step 3: Implement safe execution and hashing**

ConverterProcessExecutor builds ProcessStartInfo with UseShellExecute false, RedirectStandardOutput true, RedirectStandardError true, CreateNoWindow true, and FileName equal to the validated converter path. Pass exactly these arguments in order: --input, input path, --output, work output path, --source-epsg, number, --normal-mode, both, --normal-overrides, config path, --overwrite. Capture each stream to a 64 KiB bounded string and honor cancellation by killing the child process tree.

ArtifactManifestBuilder recursively enumerates regular files below output root, ignores files over a configured 10 GiB per-file safety cap, normalizes separators to slash, computes SHA-256 with SHA256.Create, and returns ordinal-sorted entries. The runner includes normal_override_match_report.json, conversion_report.json, tileset JSON, GLB, B3DM, and log paths that exist; it reports other files too, never silently hides them.

- [ ] **Step 4: Run tests and commit**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Converter
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests
git commit -m "feat: run converter and hash artifacts"
~~~

Expected: fake process receives no shell command and manifest is deterministic.

### Task 4: Orchestrate one leased job, heartbeat, completion, and failure

**Files:**
- Modify: Program.cs
- Create: RunnerWorkflow.cs
- Modify: WorkerApiClient.cs
- Modify: RunnerWorkflowTests.cs

**Interfaces:**
- RunnerWorkflow.RunOnceAsync(ct) returns NoWork, Completed, JobFailed, or LocalFailure.
- Completed calls complete exactly once after a zero exit code and manifest creation.
- JobFailed calls fail exactly once after a nonzero converter exit code; local configuration/API failure does not falsely complete a job.

- [ ] **Step 1: Write failing end-to-end workflow tests**

Add:

~~~csharp
[TestMethod]
public async Task Successful_job_heartbeats_then_completes_with_manifest()
{
    var api = new RecordingWorkerApiClient(ClaimedJob.Sample());
    var workflow = RunnerWorkflow.CreateForTest(api, new FakeConverterExecutor(0), new FakeManifestBuilder());
    var result = await workflow.RunOnceAsync(CancellationToken.None);

    Assert.AreEqual(RunnerResult.Completed, result);
    Assert.AreEqual(1, api.HeartbeatCalls);
    Assert.AreEqual(1, api.CompleteCalls);
    Assert.AreEqual(0, api.FailCalls);
}

[TestMethod]
public async Task Failed_converter_reports_fail_and_preserves_work_directory()
{
    var api = new RecordingWorkerApiClient(ClaimedJob.Sample());
    var files = new FakeWorkDirectoryManager();
    var workflow = RunnerWorkflow.CreateForTest(api, new FakeConverterExecutor(17), new FakeManifestBuilder(), files);
    var result = await workflow.RunOnceAsync(CancellationToken.None);

    Assert.AreEqual(RunnerResult.JobFailed, result);
    Assert.AreEqual(1, api.FailCalls);
    Assert.IsTrue(files.FailedDirectoryPreserved);
}
~~~

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Workflow
~~~

Expected: failure because orchestration does not exist.

- [ ] **Step 3: Implement RunOnceAsync**

RunOnceAsync gets the token value from Environment.GetEnvironmentVariable before claim. A missing/empty token returns LocalFailure before network I/O. A null claim returns NoWork. For a claim, create work:///jobs/<jobId>/<runId>, write normal_overrides.json from NormalOverridesJson using UTF-8 without BOM, resolve input/output locators, and start a heartbeat timer at HeartbeatSeconds. On converter exit zero, stop heartbeat, build manifest, call complete, delete only the temporary work directory. On nonzero exit, stop heartbeat, call fail with bounded stderr summary, preserve the work directory, and return JobFailed. If heartbeat fails, cancel the converter, preserve files, attempt fail once, and return JobFailed.

Program maps NoWork and Completed to exit 0, JobFailed to exit 1, and LocalFailure to exit 2.

- [ ] **Step 4: Run all Runner tests**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj
~~~

Expected: settings, protocol, converter, success, failure, no-work, and lost-heartbeat tests PASS.

- [ ] **Step 5: Commit**

~~~powershell
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests
git commit -m "feat: orchestrate one scheduled conversion job"
~~~

### Task 5: Register the task safely and verify deployment boundaries

**Files:**
- Create: deploy/Register-DjbConversionRunner.ps1
- Create: deploy/Test-DjbConversionRunner.ps1
- Modify: README.md
- Modify: history.md

**Interfaces:**
- Register-DjbConversionRunner.ps1 creates a task whose action is Runner.exe --once --config <path>.
- Test-DjbConversionRunner.ps1 starts one local Runner process and returns its exit code.

- [ ] **Step 1: Write failing script contract tests**

Add a PowerShell static test to RunnerWorkflowTests that reads both scripts and asserts Register-DjbConversionRunner.ps1 contains New-ScheduledTaskAction, New-ScheduledTaskTrigger, Register-ScheduledTask, --once, and --config; assert Test-DjbConversionRunner.ps1 contains Start-Process and -Wait.

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Script
~~~

Expected: failure because deployment scripts do not exist.

- [ ] **Step 3: Implement registration and local smoke scripts**

Register-DjbConversionRunner.ps1 takes required RunnerExe, ConfigPath, TaskName, RunAsUser, and IntervalMinutes. Resolve RunnerExe and ConfigPath before registration, reject IntervalMinutes below 5, build a New-ScheduledTaskAction with Execute set to the resolved exe and Argument set to a quoted --once --config invocation, build a repetition trigger, and register under RunAsUser. It must print the task name and action only; it never reads or writes the bearer token.

Test-DjbConversionRunner.ps1 takes RunnerExe and ConfigPath, resolves both, calls Start-Process with -Wait -PassThru -NoNewWindow and the same --once --config arguments, then exits with the child ExitCode.

Document that the task account needs read access to source, write access to artifact/work roots, outbound access only to the internal Web API, and a machine-level DJB_RUNNER_API_TOKEN environment variable. Document that no user password or token belongs in Git or the scheduled-task action.

- [ ] **Step 4: Run scripts test, build, and a no-work smoke**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Runner.Tests\Djb.ObjectRegistry.Runner.Tests.csproj --filter Script
dotnet build apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner\Djb.ObjectRegistry.Runner.csproj -c Release
pwsh -NoProfile -ExecutionPolicy Bypass -File apps\Djb.ObjectRegistry\deploy\Test-DjbConversionRunner.ps1 -RunnerExe .\apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Runner\bin\Release\net48\Djb.ObjectRegistry.Runner.exe -ConfigPath .\runner.settings.local.json
~~~

Expected: tests and build PASS; the smoke returns 0 only against a configured development API with no queued work. Task Scheduler registration and file-share ACLs remain a Windows deployment proof.

- [ ] **Step 5: Document and commit**

Update README.md with task registration, service-account permissions, environment variable name, exit codes, and the no-direct-MariaDB boundary. Add runner build/test results to history.md.

~~~powershell
git add apps\Djb.ObjectRegistry README.md history.md
git commit -m "docs: add scheduled runner deployment workflow"
~~~

## Self-Review

- Spec coverage: Tasks 1-4 implement net48 scheduling, API-only coordination, immutable JSON config, file-storage boundaries, one-job leasing, heartbeat, fail/completion auditing, and process isolation. Task 5 covers task registration and Windows service-account deployment evidence.
- Placeholder scan: every task names files, methods, endpoints, input values, expected results, and commands.
- Type consistency: RunnerSettings, WorkerApiClient, StorageLocatorResolver, ConverterProcessExecutor, ArtifactManifestBuilder, RunnerWorkflow, conversion job lease token, and NormalOverridesJson match the Registry Web plan.
