"""terraform-google-modules/terraform-example-foundation at 8cd0aac — stages 0-bootstrap,
1-org, 2-environments, 3-networks-hub-and-spoke and 4-projects (business_unit_1) — drawn by
reading the Terraform against `shapes --ontology`, its variables at their defaults, with
`enable_hub_and_spoke` set as the hub-and-spoke stage asks.
usage: python3 draw.py <out.json> [<by-region.json>]"""
import json, sys
LAYERS = ["data", "infrastructure", "ontology", "application", "business"]
# a gap is wide enough for a line to pass between two shapes, each kept clear of
PADX, PADY, GAPX, GAPY, HEAD = 3.0, 2.0, 5.0, 3.0, 3.0
# what a box writes under its name, which takes a row more of its head
UNDER = ("policies", "access", "logs to", "admits", "denies")
class Doc:
    def __init__(s, view): s.view, s.e, s.r = view, [], []
    def line(s, kind, a, b, **more): s.r.append(dict({"id": len(s.r), "kind": kind, "from": a.get("el", a)["id"], "to": b.get("el", b)["id"]}, **more))
    def out(s): return {"version": 3, "metadata": {"view": s.view}, "elements": s.e, "relations": s.r, "next_element_id": len(s.e), "next_relation_id": len(s.r)}
    # A tree of shapes is sized from its leaves up and then placed from its root down, so
    # that every shape is wholly inside the box it is said to be in and beside its siblings.
    # A box's shapes are set in rows: one row (across=True), one column (across=False), or
    # with neither said as many to a row as makes the box nearest square on the sheet,
    # where a cell is twice as tall as it is wide. A box with no name is only a row or a
    # column of the layout and takes no room of its own.
    @staticmethod
    def extent(rows, sizes):
        w = max(sum(sizes[k][0] for k in row) + GAPX * (len(row) - 1) for row in rows)
        h = sum(max(sizes[k][1] for k in row) for row in rows) + GAPY * (len(rows) - 1)
        return w, h
    def rows(s, n, sizes):
        count = len(sizes)
        if count == 0: return []
        if n.get("across") is True: return [list(range(count))]
        if n.get("across") is False: return [[k] for k in range(count)]
        ways = [[list(range(a, min(a + per, count))) for a in range(0, count, per)] for per in range(1, count + 1)]
        def score(rows):
            w, h = s.extent(rows, sizes)
            return max(w, 2 * h), w * h
        return min(ways, key=score)
    def size(s, n):
        if "kids" not in n: return n["w"], n["h"]
        n["head"] = n.get("more", 0) + (1 if any(k in n.get("facts", {}) for k in UNDER) else 0)
        sizes = [s.size(k) for k in n["kids"]]
        n["rows"] = s.rows(n, sizes)
        w, h = s.extent(n["rows"], sizes) if sizes else (0.0, 0.0)
        if n["label"]:
            w, h = max(w, len(n["label"]) + 4.0, 20.0) + 2 * PADX, max(h, 2.0) + HEAD + n.get("head", 0) + PADY
        n["w"], n["h"] = w, h
        return w, h
    def place(s, n, x, y):
        named = bool(n.get("label"))
        cy = y + (HEAD + n.get("head", 0) if named else 0)
        for row in n.get("rows", []):
            cx = x + (PADX if named else 0)
            for k in (n["kids"][j] for j in row):
                s.place(k, cx, cy)
                cx += k["w"] + GAPX
            cy += max(n["kids"][j]["h"] for j in row) + GAPY
        e = {key: v for key, v in n.items() if key not in ("kids", "across", "head", "rows", "more")}
        e.update(id=len(s.e), x=x, y=y); s.e.append(e); n["el"] = e
def leaf(kind, label, w=30.0, h=5.0, **more): return dict({"kind": kind, "label": label, "w": w, "h": h}, **more)
def box(kind, label, kids, across=None, **more): return dict({"kind": kind, "label": label, "kids": list(kids), "across": across}, **more)
GCP = {"provider": "gcp"}
R1, R2 = "us-central1", "us-west1"          # default_region, default_region_2
ENVS = [("development", "d"), ("nonproduction", "n"), ("production", "p")]
def policy(label, kind, rid, resource="google_org_policy_policy", w=0, **f): return leaf("policy", label, w=w or max(22.0, len(label) + 4.0), h=4.0, rid=rid, facts=dict(GCP, type=kind, resource=resource, **{k.replace("_", " "): v for k, v in f.items()}))
# 3-networks-hub-and-spoke/envs/shared/hierarchical_firewall.tf: one firewall policy,
# associated with the bootstrap, common and network folders and each environment's —
# drawn in each of the six, with the one rid
FIREWALL = True
def folder(label, kids, across=None, rid="", more=None):
    mine = [policy("common-firewall-rules", "firewall policy", "module.hierarchical_firewall_policy", "google_compute_firewall_policy", rules="RFC 1918 ingress and egress go on to the next policy")] if more else []
    return box("organization", label, mine + list(kids), across, rid=rid, facts=dict(GCP, type="folder", resource="google_folder"))
def project(label, kids=(), across=None, rid="", env=""): return box("project", label, kids, across, rid=rid, facts=dict(GCP, resource="google_project", **({"environment": env} if env else {})))
def vpc(label, kids, rid="", across=True): return box("network", label, kids, across, rid=rid, facts=dict(GCP, type="VPC", resource="google_compute_network"))
# every subnet is as wide as the widest name, so that a region's subnets stand in one
# column down the network folder and one location can be drawn across them all
def subnet(name, cidr, region, tier="private"): return leaf("network", name, w=44.0, h=7.0, facts=dict(GCP, type="subnet", cidr=cidr, tier=tier, resource="google_compute_subnetwork"), tags={"region": region})
def regions(code, primary, proxy):
    return [box("network", "", [subnet(f"sb-{code}-{r}", primary[n], r), subnet(f"sb-{code}-{r}-proxy", proxy[n], r, "proxy only")], across=False) for n, r in enumerate((R1, R2))]

docs = {l: Doc(l) for l in LAYERS}
i = docs["infrastructure"]

# --- 0-bootstrap/main.tf, build_cb.tf --------------------------------------------------
state = leaf("storage", "terraform state bucket", rid="module.seed_bootstrap.gcs_bucket_tfstate", facts=dict(GCP, type="object", versioning="on", encryption="customer-managed key", resource="google_storage_bucket"))
builder = leaf("artifact", "tf-cloudbuilder", rid="module.tf_cloud_builder", facts=dict(GCP, type="container image", registry="Artifact Registry", resource="google_artifact_registry_repository"))
bootstrap = folder("fldr-bootstrap", [project("prj-b-seed", [state], rid="module.seed_bootstrap"), project("prj-b-cicd", [builder], rid="module.tf_source")], rid="google_folder.bootstrap", more=FIREWALL)

# --- 1-org/envs/shared: folders.tf, projects.tf, log_sinks.tf --------------------------
logs_bucket = leaf("storage", "org logs bucket", rid="module.logs_export.storage", facts=dict(GCP, type="object", resource="google_storage_bucket"))
logs_agg = leaf("storage", "AggregatedLogs", rid="module.logs_export.project", facts=dict(GCP, type="log bucket", resource="google_logging_project_bucket_config"))
logs_bq = leaf("database", "ds_c_prj_aggregated_logs_analytics", w=40.0, rid="module.logs_export.linked_dataset", facts=dict(GCP, engine="bigquery", type="warehouse", resource="google_logging_linked_dataset"))
billing = leaf("database", "billing_data", rid="google_bigquery_dataset.billing_dataset", facts=dict(GCP, engine="bigquery", type="warehouse", resource="google_bigquery_dataset"))
common = folder("fldr-common", [
    project("prj-c-logging", [logs_bucket, logs_agg, logs_bq], rid="module.org_audit_logs", env="common"),
    project("prj-c-billing-export", [billing], rid="module.org_billing_export", env="common"),
    box("organization", "", [project("prj-c-kms", rid="module.common_kms", env="common"), project("prj-c-secrets", rid="module.org_secrets", env="common"), project("prj-c-scc", rid="module.scc_notifications", env="common")], across=True),
], rid="google_folder.common", more=FIREWALL)

# --- 3-networks-hub-and-spoke: envs/shared/net-hubs.tf, modules/base_env/main.tf -------
# ncc_hub_config { create_hub = true, preset_topology = "STAR" }: the hub's VPC is its centre
ncc = leaf("gateway", "ncc-hub-common", rid="module.shared_vpc.ncc_hub", facts=dict(GCP, type="Network Connectivity Center hub", resource="google_network_connectivity_hub"), tags={"topology": "STAR"})
hub = vpc("svpc-hub", regions("c-svpc-hub", ["10.8.0.0/18", "10.9.0.0/18"], ["10.26.0.0/23", "10.27.0.0/23"]), rid="module.shared_vpc")
hub["more"] = 3   # rows under its name for the two regions' names, which are drawn across it
nets = [project("prj-net-hub", [hub, ncc], rid="module.network_hub", env="network")]
RANGES = {"d": (["10.8.64.0/18", "10.9.64.0/18"], ["10.26.2.0/23", "10.27.2.0/23"]), "n": (["10.8.128.0/18", "10.9.128.0/18"], ["10.26.4.0/23", "10.27.4.0/23"]), "p": (["10.8.192.0/18", "10.9.192.0/18"], ["10.26.6.0/23", "10.27.6.0/23"])}
spokes = {}
for env, c in ENVS:
    spokes[c] = vpc("svpc-spoke", regions(f"{c}-svpc", *RANGES[c]), rid=f"{env}: module.base_env.module.shared_vpc")
    nets.append(project(f"prj-{c}-svpc", [spokes[c]], rid=f'module.environment_network["{env}"]', env=env))
nets.append(project("prj-net-interconnect", rid="module.interconnect", env="network"))
network = folder("fldr-network", nets, across=False, rid="google_folder.network", more=FIREWALL)

# --- 2-environments/modules/env_baseline; 4-projects/modules/base_env ------------------
PEER = {"d": "10.3.64.0/21", "n": "10.3.128.0/21", "p": "10.3.192.0/21"}
CONF = {"d": "10.4.64.0/24", "n": "10.4.128.0/24", "p": "10.4.192.0/24"}
NCCS = {"d": "10.100.0.0/24", "n": "10.101.0.0/24", "p": "10.102.0.0/24"}
envs, peered, sample = [], {}, {}
# an address is one thing only within the state it is in, and each environment is a state
# of its own: the address is written after the environment, so that three are three
def scoped(env, n):
    # but a policy set on several folders, which is one thing in all of them
    if n.get("rid") and n["kind"] != "policy": n["rid"] = f"{env}: {n['rid']}"
    for k in n.get("kids", []): scoped(env, k)
    return n
for env, c in ENVS:
    # example_storage_cmek.tf, in the project attached to the shared VPC
    bucket = leaf("storage", "cmek-encrypted bucket", rid="module.gcs_buckets", facts=dict(GCP, type="object", encryption="customer-managed key", resource="google_storage_bucket"))
    # example_peering_project.tf: module.peering_network, peered to the environment's spoke
    peered[c] = vpc(f"vpc-{c}-peering-base", [subnet(f"sb-{c}-bu1-peered-{R1}", PEER[c], R1)], rid="module.peering_network")
    conf = vpc(f"vpc-{c}-bu1-conf-space", [subnet(f"sb-{c}-bu1-conf-space-{R1}", CONF[c], R1)], rid="module.confidential_space_network")
    # example_ncc_project.tf: a VPC of its own, a spoke of the hub
    sample[c] = vpc("sample-spoke", [subnet(f"sb-{c}-ncc-{R1}", NCCS[c], R1)], rid="module.sample_ncc_vpc")
    # example_storage_cmek.tf: module.kms, the key ring the bucket's key is on, in the
    # environment's kms project
    ring = leaf("managed_service", "sample-keyring", rid="module.kms", facts=dict(GCP, type="key ring", resource="google_kms_key_ring"), tags={"key": "crypto-key-example"})
    bu = folder(f"fldr-{env}-bu1", [
        box("organization", "", [project(f"prj-{c}-bu1-sample-svpc", [bucket], rid="module.shared_vpc_project", env=env), project(f"prj-{c}-bu1-sample-floating", rid="module.floating_project", env=env)], across=False),
        project(f"prj-{c}-bu1-sample-peering", [peered[c]], rid="module.peering_project", env=env),
        project(f"prj-{c}-bu1-conf-space", [conf], rid="module.confidential_space_project", env=env),
        project(f"prj-{c}-bu1-sample-ncc", [sample[c]], rid="module.ncc_project", env=env),
    ], rid="google_folder.env_business_unit")
    envs.append(scoped(env, folder(f"fldr-{env}", [box("organization", "", [project(f"prj-{c}-kms", [ring], rid="module.env_kms", env=env), project(f"prj-{c}-secrets", rid="module.env_secrets", env=env)], across=False), bu], rid="google_folder.env", more=FIREWALL)))

# --- 1-org/envs/shared/org_policy.tf: set on the organization ---------------------------
BOOLEAN = "no nested virtualization, no serial port, no default network, no project lien removal, no external IPv6, zonal DNS only, OS Login, no public IP on SQL, no authorized networks on SQL, no service account keys made or uploaded, no automatic grants, uniform bucket access, no public buckets"
rules = [
    policy("boolean constraints", "organization policy", "module.organization_policies_type_boolean", effect="deny", rules=BOOLEAN, for_each="14 constraints"),
    policy("vmExternalIpAccess", "organization policy", "module.org_vm_external_ip_access", effect="deny", rules="no VM has an external address"),
    policy("restrictProtocolForwarding", "organization policy", "module.restrict_protocol_fowarding", effect="allow", rules="internal only"),
    policy("allowedPolicyMemberDomains", "organization policy", "module.org_domain_restricted_sharing", effect="allow", rules="the organization's own domain"),
    policy("allowedContactDomains", "organization policy", "module.domain_restricted_contacts", effect="allow", rules="essential_contacts_domains_to_allow"),
    policy("allowedWorkerPools", "organization policy", "module.allowed_worker_pools", effect="allow", rules="the private Cloud Build pool"),
    policy("access policy", "access context policy", "google_access_context_manager_access_policy.access_policy", "google_access_context_manager_access_policy", when="create_access_context_manager_access_policy"),
]
# log_sinks.tf: module.logs_export, one sink on the organization to three destinations
sink = leaf("managed_service", "organization log sink", rid="module.logs_export", facts=dict(GCP, type="log sink", resource="google_logging_organization_sink"))
org = box("organization", "organization", [
    box("organization", "", rules + [sink], across=True),
    box("organization", "", [network, box("organization", "", [box("organization", "", [bootstrap, common], across=True), envs[0]], across=False), box("organization", "", envs[1:], across=False)], across=True),
], across=False, facts=dict(GCP, resource="google_organization"))
i.size(org)
i.place(org, 4.0, 4.0)
# a box with no name was only a row or a column of the layout
i.e = [e for e in i.e if e["label"] != ""]
for n, e in enumerate(i.e): e["id"] = n

# default_region and default_region_2: every shared VPC has a subnet and a proxy-only
# subnet in each, and a VPC is in no region itself. One location for each region, across
# the four networks of the network folder.
shared = [e for e in i.e if e["kind"] == "network" and e["label"].startswith(("sb-c-svpc", "sb-d-svpc", "sb-n-svpc", "sb-p-svpc"))]
for r in (R1, R2):
    mine = [e for e in shared if e["tags"]["region"] == r]
    x, y = min(e["x"] for e in mine) - 2, min(e["y"] for e in mine) - 3
    w, h = max(e["x"] + e["w"] for e in mine) + 2 - x, max(e["y"] + e["h"] for e in mine) + 2 - y
    i.e.append(dict(leaf("location", r, w=w, h=h, facts=dict(GCP, type="region", code=r)), id=len(i.e), x=x, y=y))
for e in i.e: e.get("tags", {}).pop("region", None)

for c in "dnp":
    # ncc_hub_config { create_hub = false, uri = local.ncc_hub_uri, spoke_group = "edge" }
    i.line("network_link", spokes[c], ncc, facts={"medium": "NCC VPC spoke"})
    i.line("network_link", sample[c], ncc, facts={"medium": "NCC VPC spoke"})
    # module.peering: local_network to the environment's shared VPC
    i.line("network_link", peered[c], spokes[c], facts={"medium": "peering"})
i.line("network_link", hub, ncc, facts={"medium": "NCC VPC spoke"})
for store in (logs_bucket, logs_agg, logs_bq): i.line("routes", sink, store, facts={"protocol": "https"})

ws = {"version": 4, "current": 0, "tabs": [{"name": "gcp foundation", "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)

# --- the same things, drawn by region ---------------------------------------------------
# A box is where a thing is, and a sheet has room to say one such thing of it: above, a
# subnet is drawn in its VPC and its VPC in its project. What that leaves unsaid is said
# here, of the same shapes — the same kind, name, rid and facts — so that a workbench
# reads the two files as one model: every subnet in its region, and each environment's
# shared subnets across the service project they are shared with
# (example_shared_vpc_project.tf: shared_vpc_subnets = local.subnets_self_links).
if len(sys.argv) > 2:
    r = Doc("infrastructure")
    def again(label, x, y, w=None, h=None):
        e = dict(next(e for e in i.e if e["label"] == label), id=len(r.e), x=x, y=y)
        if w: e.update(w=w, h=h)
        r.e.append(e)
    COLS, RIGHT = (4.0, 52.0, 100.0), (190.0, 238.0)
    rows = [("c-svpc-hub", None)] + [(f"{c}-svpc", c) for _, c in ENVS]
    y = 11.0
    for code, c in rows:
        again(f"sb-{code}-{R1}-proxy", COLS[1], y); again(f"sb-{code}-{R1}", COLS[2], y)
        again(f"sb-{code}-{R2}", RIGHT[0], y); again(f"sb-{code}-{R2}-proxy", RIGHT[1], y)
        if c:
            # partly over the subnet of each region, and so partly over each region
            again(f"prj-{c}-bu1-sample-svpc", 134.0, y - 3, 66.0, 12.0)
            for n, name in enumerate((f"sb-{c}-bu1-peered-{R1}", f"sb-{c}-bu1-conf-space-{R1}", f"sb-{c}-ncc-{R1}")): again(name, COLS[n], y + 10)
        y += 24.0 if c else 12.0
    again(R1, 0.0, 4.0, 150.0, y - 4); again(R2, 180.0, 4.0, 108.0, y - 4)
    ws = {"version": 4, "current": 0, "tabs": [{"name": "gcp foundation by region", "layers": [(r if l == "infrastructure" else Doc(l)).out() for l in LAYERS], "layer": 1}]}
    json.dump(ws, open(sys.argv[2], "w"), indent=1)
