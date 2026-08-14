# DJB Registry Web and MariaDB Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Build the .NET 10 internal management website and MariaDB registry that records delivery lineage, manages confirmed normal libraries, creates immutable conversion jobs, and provides the job API consumed by the scheduled Runner.

**Architecture:** Create a new ASP.NET Core 10 Razor Pages host with Minimal API route groups: Windows-authenticated management pages plus token-authenticated internal worker routes. The Web application and its separate .NET 10 migration utility are the only MariaDB clients; files live in controlled storage and are referenced by immutable locator/hash records. The .NET Framework Runner is deliberately deferred to its own plan and talks only to the internal API.

**Tech Stack:** .NET SDK 10.0.302, ASP.NET Core 10, Razor Pages, Minimal APIs, MariaDB, MySqlConnector ADO.NET provider, xUnit, Microsoft.AspNetCore.Mvc.Testing, IIS Windows Authentication for management users.

## Global Constraints

- Create this as a new app under apps/Djb.ObjectRegistry; do not mix .NET server code into Rust src.
- Production source of truth is MariaDB. project_registry.sqlite is only an earlier one-time import source; no SQLite/MariaDB dual-write or sync.
- Use parameterized MySqlCommand calls; never concatenate user, locator, GlobalId, or JSON input into SQL.
- The Web app and DbMigrator are the only MariaDB clients. The future net48 Runner has no database connection string.
- Store IFC, GLB, 3D Tiles, and full logs in controlled storage, never MariaDB blobs; persist only hashes, sizes, locators, and manifests.
- The management site assumes IIS plus Windows Integrated Authentication. Internal worker calls use a separate bearer token read from server configuration, never a task command-line argument.
- Apply schema migrations from the DbMigrator before site deployment; never create tables during an HTTP request.
- Converter configuration remains resolved_normal_overrides.json and contains only current-snapshot GlobalIds and profiles.

---

## File Structure

- Create: apps/Djb.ObjectRegistry/Djb.ObjectRegistry.sln — solution root.
- Create: apps/Djb.ObjectRegistry/Directory.Build.props — net10 C# compiler and warning policy.
- Create: apps/Djb.ObjectRegistry/Directory.Packages.props — committed, centrally pinned package versions.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Djb.ObjectRegistry.Web.csproj — Razor Pages and internal API host.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Program.cs — modern WebApplication composition.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/RegistryContracts.cs — records and enums.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/IRegistryStore.cs — only persistence interface used by services.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/MariaDbRegistryStore.cs — parameterized SQL implementation.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/RegistryService.cs — delivery, asset, snapshot, family, member, and resolver rules.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Jobs/ConversionJobService.cs — transaction-safe claim and state transitions.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Storage/ControlledStorage.cs — allowlisted locator reader and artifact manifest validator.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Pages/Families/Index.cshtml and Index.cshtml.cs — confirmed family/member management.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Pages/Jobs/Index.cshtml, Index.cshtml.cs, Details.cshtml, Details.cshtml.cs — job list and audit display.
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.DbMigrator/Djb.ObjectRegistry.DbMigrator.csproj and Program.cs — explicit schema application.
- Create: apps/Djb.ObjectRegistry/sql/001_initial.sql — complete MariaDB schema.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Web.Tests/Djb.ObjectRegistry.Web.Tests.csproj and RegistryWebTests.cs — API and policy tests.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Web.Tests/TestWebApplicationFactory.cs — test-only authenticated principal and FakeRegistryStore registration.
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.MariaDb.IntegrationTests/Djb.ObjectRegistry.MariaDb.IntegrationTests.csproj and MariaDbSchemaTests.cs — opt-in real MariaDB checks.
- Create: apps/Djb.ObjectRegistry/deploy/appsettings.Production.example.json — redacted options structure.
- Create: apps/Djb.ObjectRegistry/deploy/Apply-DjbRegistrySchema.ps1 — invokes DbMigrator, never the web host.
- Modify: README.md, history.md — link the delivered application and migration procedure after verification.

### Task 1: Scaffold the .NET 10 host, explicit migrator, and test harness

**Files:**
- Create: every solution and project file named above except feature implementations and SQL.
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Program.cs
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Web.Tests/RegistryWebTests.cs

**Interfaces:**
- Produces GET /health/live returning HTTP 200 and JSON { "status": "live" }.
- Produces GET /health/ready returning HTTP 503 until IRegistryStore.CanConnectAsync succeeds.
- Produces an application Program class visible to WebApplicationFactory<Program>.

- [ ] **Step 1: Scaffold solution and projects**

Run from the repository root:

~~~powershell
New-Item -ItemType Directory -Force apps\Djb.ObjectRegistry\src, apps\Djb.ObjectRegistry\tests, apps\Djb.ObjectRegistry\sql, apps\Djb.ObjectRegistry\deploy
dotnet new sln --name Djb.ObjectRegistry --output apps\Djb.ObjectRegistry
dotnet new webapp --framework net10.0 --name Djb.ObjectRegistry.Web --output apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Web
dotnet new console --framework net10.0 --name Djb.ObjectRegistry.DbMigrator --output apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.DbMigrator
dotnet new xunit --framework net10.0 --name Djb.ObjectRegistry.Web.Tests --output apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests
dotnet new xunit --framework net10.0 --name Djb.ObjectRegistry.MariaDb.IntegrationTests --output apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.MariaDb.IntegrationTests
dotnet sln apps\Djb.ObjectRegistry\Djb.ObjectRegistry.sln add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Web\Djb.ObjectRegistry.Web.csproj apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.DbMigrator\Djb.ObjectRegistry.DbMigrator.csproj apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.MariaDb.IntegrationTests\Djb.ObjectRegistry.MariaDb.IntegrationTests.csproj
~~~

Add a project reference from Web.Tests to Web. Add Microsoft.AspNetCore.Mvc.Testing version 10.0.11 to Web.Tests. Add Microsoft.AspNetCore.Authentication.Negotiate version 10.0.11 to Web. Add MySqlConnector using the newest stable version confirmed by the NuGet restore in this commit, then record that exact version in Directory.Packages.props.

- [ ] **Step 2: Write failing host tests**

Create RegistryWebTests.cs:

~~~csharp
using Microsoft.AspNetCore.Mvc.Testing;

public sealed class RegistryWebTests(WebApplicationFactory<Program> factory)
    : IClassFixture<WebApplicationFactory<Program>>
{
    [Fact]
    public async Task Live_health_is_available_without_database()
    {
        using var client = factory.CreateClient();
        var response = await client.GetAsync("/health/live");
        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Contains("\"status\":\"live\"", await response.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task Ready_health_is_unavailable_when_registry_store_is_unreachable()
    {
        using var client = factory.CreateClient();
        var response = await client.GetAsync("/health/ready");
        Assert.Equal(HttpStatusCode.ServiceUnavailable, response.StatusCode);
    }
}
~~~

- [ ] **Step 3: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --no-restore
~~~

Expected: failure because Program and both health routes are absent.

- [ ] **Step 4: Implement the minimal host**

In Program.cs use the modern composition:

~~~csharp
var builder = WebApplication.CreateBuilder(args);
builder.Services.AddRazorPages();
builder.Services.AddProblemDetails();
builder.Services.AddHealthChecks();
builder.Services.AddAuthentication(NegotiateDefaults.AuthenticationScheme).AddNegotiate();
builder.Services.AddAuthorization(options => options.AddPolicy("Management", policy => policy.RequireAuthenticatedUser()));
builder.Services.AddSingleton<IRegistryStore, UnconfiguredRegistryStore>();
var app = builder.Build();
app.UseExceptionHandler();
app.UseStaticFiles();
app.UseRouting();
app.UseAuthentication();
app.UseAuthorization();
app.MapRazorPages();
app.MapGet("/health/live", () => Results.Ok(new { status = "live" }));
app.MapGet("/health/ready", async (IRegistryStore store, CancellationToken ct) =>
    await store.CanConnectAsync(ct)
        ? Results.Ok(new { status = "ready" })
        : Results.StatusCode(StatusCodes.Status503ServiceUnavailable));
app.Run();
public partial class Program;
~~~

UnconfiguredRegistryStore.CanConnectAsync returns false and every data operation throws InvalidOperationException with the configuration key that is missing. This lets live health pass before MariaDB configuration exists.

- [ ] **Step 5: Run tests and commit the host slice**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj
git add apps\Djb.ObjectRegistry
git commit -m "feat: scaffold DJB registry web host"
~~~

Expected: both tests PASS.

### Task 2: Apply a MariaDB schema through a one-purpose migration utility

**Files:**
- Create: apps/Djb.ObjectRegistry/sql/001_initial.sql
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.DbMigrator/Program.cs
- Create: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.MariaDb.IntegrationTests/MariaDbSchemaTests.cs
- Create: apps/Djb.ObjectRegistry/deploy/Apply-DjbRegistrySchema.ps1

**Interfaces:**
- Produces schema_migration(version, applied_at_utc, script_sha256).
- Produces the ten Registry tables and two job tables defined in the approved schema.
- DbMigrator exits nonzero for an edited previously-applied script hash.

- [ ] **Step 1: Write failing migration tests**

Create MariaDbSchemaTests.cs. It reads DJB_REGISTRY_TEST_CONNECTION; when the variable is missing, return after writing a test log that real-MariaDB verification was skipped. When it is set, create a database name beginning djb_registry_test_, run DbMigrator against it, and assert these information_schema tables exist:

~~~csharp
var expected = new[] {
    "delivery", "source_file", "model_asset", "source_asset_link",
    "ifc_snapshot", "ifc_object", "render_profile", "object_family",
    "object_member", "family_candidate", "conversion_job",
    "conversion_job_event", "conversion_run", "resolved_normal_override"
};
~~~

Add a second test that reruns DbMigrator and asserts schema_migration has one row for 001_initial.sql.

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.MariaDb.IntegrationTests\Djb.ObjectRegistry.MariaDb.IntegrationTests.csproj
~~~

Expected: if the environment variable is set, fail because SQL and DbMigrator are absent; otherwise pass with the explicit external-boundary log.

- [ ] **Step 3: Write the complete initial schema**

Create sql/001_initial.sql. Use InnoDB, utf8mb4, CHAR(36) primary IDs, CHAR(64) SHA-256 values, BIGINT for size, DATETIME(6) UTC timestamps, and TEXT for JSON semantics. Implement the tables and constraints from the approved schema, including:

~~~sql
CREATE TABLE schema_migration (
  version VARCHAR(128) NOT NULL PRIMARY KEY,
  applied_at_utc DATETIME(6) NOT NULL,
  script_sha256 CHAR(64) NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE conversion_job (
  job_id CHAR(36) NOT NULL PRIMARY KEY,
  snapshot_id CHAR(36) NOT NULL,
  requested_by VARCHAR(256) NOT NULL,
  requested_at_utc DATETIME(6) NOT NULL,
  requested_profile_revision CHAR(64) NOT NULL,
  input_config_sha256 CHAR(64) NOT NULL,
  state VARCHAR(16) NOT NULL,
  attempt_count INT NOT NULL DEFAULT 0,
  lease_owner VARCHAR(256) NULL,
  lease_token CHAR(64) NULL,
  lease_expires_at_utc DATETIME(6) NULL,
  storage_locator TEXT NOT NULL,
  CONSTRAINT ck_conversion_job_state CHECK (state IN ('queued','claimed','running','completed','failed','cancelled')),
  CONSTRAINT fk_conversion_job_snapshot FOREIGN KEY (snapshot_id) REFERENCES ifc_snapshot(snapshot_id),
  INDEX ix_conversion_job_state_requested (state, requested_at_utc),
  INDEX ix_conversion_job_lease_expires (lease_expires_at_utc)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
~~~

Implement every other table and unique/index constraint written in the design: unique delivery manifest hash; unique source file by delivery/relative path; formal-only canonical asset uniqueness; unique snapshot content hash; unique snapshot/global_id; unique family code; unique family/asset/dgn member; unique run/object resolved override; and job event index by job/time.

- [ ] **Step 4: Implement DbMigrator and deployment wrapper**

DbMigrator accepts exactly --connection-string and --scripts-dir. It opens a MySqlConnection, begins a transaction, creates schema_migration if absent, computes SHA-256 for each sorted *.sql file, rejects an existing version with a different hash, executes new scripts, and inserts the migration row in the same transaction.

Apply-DjbRegistrySchema.ps1 reads only DJB_REGISTRY_CONNECTION from the process environment and invokes:

~~~powershell
dotnet run --project ..\src\Djb.ObjectRegistry.DbMigrator\Djb.ObjectRegistry.DbMigrator.csproj -- --connection-string $env:DJB_REGISTRY_CONNECTION --scripts-dir ..\sql
~~~

It must throw when the variable is absent and must never print the connection string.

- [ ] **Step 5: Run migration tests and commit**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.MariaDb.IntegrationTests\Djb.ObjectRegistry.MariaDb.IntegrationTests.csproj
git add apps\Djb.ObjectRegistry\sql apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.DbMigrator apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.MariaDb.IntegrationTests apps\Djb.ObjectRegistry\deploy
git commit -m "feat: add MariaDB registry schema migrator"
~~~

Expected: opt-in test proves first apply and idempotent second apply.

### Task 3: Implement Registry persistence, import, and normal-library resolution

**Files:**
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/RegistryContracts.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/IRegistryStore.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/MariaDbRegistryStore.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/RegistryService.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Storage/ControlledStorage.cs
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Program.cs
- Modify: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Web.Tests/RegistryWebTests.cs

**Interfaces:**
- Produces POST /api/admin/deliveries, POST /api/admin/snapshots/import-metadata, POST /api/admin/families, and POST /api/admin/families/{familyId}/members.
- Produces ResolvedNormalOverrides with only exact current-snapshot GlobalIds and status records for matched, missing, ambiguous, and disabled.
- ControlledStorage.OpenReadAsync(locator) accepts only configured locator schemes and root mappings.

- [ ] **Step 1: Write failing service and endpoint tests**

Add TestWebApplicationFactory that replaces Negotiate with a test authentication handler for requests carrying X-Test-User and registers FakeRegistryStore. Use its authenticated client in this vertical-slice test:

~~~csharp
[Fact]
public async Task Confirmed_asset_and_dgn_member_resolves_to_current_global_id()
{
    var response = await _client.PostAsJsonAsync("/api/admin/snapshots/import-metadata", new {
        snapshot_id = SnapshotId, asset_id = AssetId,
        metadata = new[] { new { global_id = "1wwsPicLnDL8yPqszPmKAd", dgn_element = "1354531" } }
    });
    response.EnsureSuccessStatusCode();

    await _client.PostAsJsonAsync($"/api/admin/families/{FamilyId}/members", new {
        asset_id = AssetId, dgn_element = "1354531", profile = "full_smooth"
    });

    var resolved = await _client.GetFromJsonAsync<ResolvedNormalOverrides>(
        $"/api/admin/snapshots/{SnapshotId}/normal-overrides");
    Assert.Contains(resolved.Overrides, x => x.GlobalId == "1wwsPicLnDL8yPqszPmKAd");
}
~~~

Add cases that a bare DGN element from a different asset is not matched and that two objects sharing one current GlobalId result in ambiguous with no output override.

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --filter Registry
~~~

Expected: routes and resolver types do not exist.

- [ ] **Step 3: Implement contracts and services**

In RegistryContracts.cs define immutable records DeliveryInput, SourceFileInput, ModelAssetInput, SnapshotImportRequest, ObjectFamilyInput, ObjectMemberInput, ResolvedNormalOverride, ResolutionStatus, and ResolvedNormalOverrides. Use strings for IDs on HTTP routes but parse as Guid inside services.

IRegistryStore exposes these exact methods:

~~~csharp
Task<bool> CanConnectAsync(CancellationToken ct);
Task CreateDeliveryAsync(DeliveryInput input, CancellationToken ct);
Task ImportSnapshotObjectsAsync(SnapshotImportRequest input, CancellationToken ct);
Task<Guid> CreateFamilyAsync(ObjectFamilyInput input, CancellationToken ct);
Task AddConfirmedMemberAsync(ObjectMemberInput input, CancellationToken ct);
Task<IReadOnlyList<CurrentIfcObject>> ListSnapshotObjectsAsync(Guid snapshotId, CancellationToken ct);
Task<IReadOnlyList<ConfirmedMember>> ListConfirmedMembersAsync(CancellationToken ct);
~~~

RegistryService resolves only an object whose asset_id and dgn_element match exactly one confirmed member. It emits a no-override status for missing evidence, zero current objects, duplicate current objects, or a disabled member. MariaDbRegistryStore uses named MySqlParameter values for every value and wraps SnapshotImportObjectsAsync in one transaction.

ControlledStorage rejects rooted local paths sent by callers. It maps only storage schemes named source, work, and artifact to roots defined in StorageOptions; it validates the resolved canonical path starts with that configured root.

- [ ] **Step 4: Map API endpoints and run tests**

Map the four routes under an authenticated /api/admin route group. Return ProblemDetails for validation or conflict errors. Use HTTP 201 for created delivery/family/member, HTTP 200 for import/resolution, and HTTP 409 for a duplicate formal canonical model asset.

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --filter Registry
~~~

Expected: exact composite-key member test passes; bare DGN and ambiguous GlobalId cases have no generated override.

- [ ] **Step 5: Commit**

~~~powershell
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Web apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests
git commit -m "feat: add registry and normal library API"
~~~

### Task 4: Implement durable job creation and worker API lease transitions

**Files:**
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Jobs/ConversionJobContracts.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Jobs/ConversionJobService.cs
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/IRegistryStore.cs
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Features/Registry/MariaDbRegistryStore.cs
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Program.cs
- Modify: apps/Djb.ObjectRegistry/tests/Djb.ObjectRegistry.Web.Tests/RegistryWebTests.cs

**Interfaces:**
- Produces POST /api/admin/conversion-jobs.
- Produces POST /api/internal/v1/workers/{workerId}/jobs/claim, POST /api/internal/v1/jobs/{jobId}/heartbeat, POST /api/internal/v1/jobs/{jobId}/complete, and POST /api/internal/v1/jobs/{jobId}/fail.
- Claim returns either HTTP 204 or ClaimedConversionJob with JobId, RunId, LeaseToken, LeaseSeconds, InputLocator, OutputLocator, SourceEpsg, and NormalOverridesJson.

- [ ] **Step 1: Write failing state-machine tests**

Add these Web.Tests cases with FakeRegistryStore transaction behavior:

~~~csharp
[Fact]
public async Task Only_one_worker_can_claim_one_queued_job()
{
    var job = await CreateQueuedJobAsync();
    var first = await ClaimAsync("worker-a");
    var second = await ClaimAsync("worker-b");

    Assert.Equal(job.JobId, first!.JobId);
    Assert.Null(second);
}

[Fact]
public async Task Completion_with_wrong_lease_token_is_forbidden()
{
    var claim = await ClaimAsync("worker-a");
    var response = await _client.PostAsJsonAsync(
        $"/api/internal/v1/jobs/{claim!.JobId}/complete",
        new { run_id = claim.RunId, lease_token = "wrong", exit_code = 0, artifacts = Array.Empty<object>() });
    Assert.Equal(HttpStatusCode.Forbidden, response.StatusCode);
}
~~~

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --filter Job
~~~

Expected: job routes and claim service do not exist.

- [ ] **Step 3: Implement the job transaction rules**

Create ConversionJobService with CreateAsync, ClaimAsync, HeartbeatAsync, CompleteAsync, and FailAsync. In MariaDbRegistryStore ClaimAsync use one transaction: mark expired claimed/running runs abandoned and append an event, then SELECT one queued job ordered by requested_at_utc FOR UPDATE, update its lease owner/token/expiry and state, create a conversion_run, and append a claimed event before commit.

NormalOverridesJson is produced by RegistryService at job creation, stored as an immutable artifact file through ControlledStorage, hashed into input_config_sha256, and returned only to the worker holding the lease. Never recompute a job’s configuration after it has been queued.

Administrative endpoints require the Management policy. Internal endpoints use a RunnerTokenEndpointFilter that compares the bearer token to RunnerApiOptions.Token loaded from protected configuration before the handler runs; the filter does not use Windows cookies and never writes the token to logs.

- [ ] **Step 4: Run state-machine tests**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --filter Job
~~~

Expected: one claim succeeds, wrong token is forbidden, valid heartbeat extends only its own lease, and complete/fail each append immutable conversion_job_event rows.

- [ ] **Step 5: Commit**

~~~powershell
git add apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Web apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests
git commit -m "feat: add durable conversion job API"
~~~

### Task 5: Add the minimum management pages and deployable operational checks

**Files:**
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Pages/Families/Index.cshtml and Index.cshtml.cs
- Create: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Pages/Jobs/Index.cshtml, Index.cshtml.cs, Details.cshtml, Details.cshtml.cs
- Create: apps/Djb.ObjectRegistry/deploy/appsettings.Production.example.json
- Modify: apps/Djb.ObjectRegistry/src/Djb.ObjectRegistry.Web/Program.cs
- Modify: README.md
- Modify: history.md

**Interfaces:**
- Families page lists family, default profile, confirmed member count, and add-member form requiring asset plus DGN element.
- Jobs page lists state, snapshot, requested time, lease expiry, and last event; details displays the immutable config hash and artifact manifest hash.
- Provides /health/live and /health/ready for IIS monitoring.

- [ ] **Step 1: Write failing page and authorization tests**

Add tests that unauthenticated calls to /Families, /Jobs, and /api/admin/conversion-jobs receive HTTP 401 or 403, while /health/live remains HTTP 200. Render the pages under a test Windows-authenticated principal and assert they contain Family, DGN element, job state, input config SHA-256, and artifact manifest SHA-256 labels.

- [ ] **Step 2: Run tests to verify failure**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj --filter Page
~~~

Expected: pages and authorization policy are absent.

- [ ] **Step 3: Implement pages, options validation, and observability**

Configure Negotiate authentication before authorization. Bind MariaDbOptions, StorageOptions, and RunnerApiOptions with ValidateOnStart; the production example has empty values and comments only, never secrets. Add structured logs for job_id, run_id, snapshot_id, and worker_id; do not log bearer tokens, IFC properties, or raw connection strings.

Families/Index posts only ObjectMemberInput values and displays server ProblemDetails validation messages. Jobs/Details shows status and audit history but never maps a storage locator to a public URL; downloads remain a later authenticated artifact endpoint.

- [ ] **Step 4: Run all Web tests and publish smoke**

~~~powershell
dotnet test apps\Djb.ObjectRegistry\tests\Djb.ObjectRegistry.Web.Tests\Djb.ObjectRegistry.Web.Tests.csproj
dotnet publish apps\Djb.ObjectRegistry\src\Djb.ObjectRegistry.Web\Djb.ObjectRegistry.Web.csproj -c Release -o .\artifacts\djb-registry-web
git -c core.whitespace=cr-at-eol diff --check
~~~

Expected: tests, publish, and whitespace check PASS. A real IIS/MariaDB deployment remains a separate environment proof.

- [ ] **Step 5: Document and commit**

Document the MariaDB migration command, required protected configuration keys, Windows-auth deployment assumption, and health endpoints in README.md. Add the result to history.md.

~~~powershell
git add apps\Djb.ObjectRegistry README.md history.md
git commit -m "feat: add DJB registry management website"
~~~

## Self-Review

- Spec coverage: schema tables, source traceability, exact composite-key library resolution, JSON-only converter contract, MariaDB ownership, external files, jobs, leases, audit events, and the .NET 10 management surface map to Tasks 1-5.
- Placeholder scan: each task gives exact files, route names, public types, commands, and failure/success expectations.
- Type consistency: IRegistryStore, RegistryService, ConversionJobService, ResolvedNormalOverrides, conversion_job, conversion_run, and conversion_job_event use the same names across tasks and form the API contract used by the Runner plan.
