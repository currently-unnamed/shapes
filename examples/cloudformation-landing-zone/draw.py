"""An AWS landing zone from three public CloudFormation sources, drawn by reading the
templates against `shapes --ontology`, their parameters at their defaults:

  organization  CloudFormationForAWSOrganizations.yaml, from the AWS Security Blog post
                "Deploy AWS Organizations resources by using CloudFormation"
  logging       aws-samples/aws-security-reference-architecture-examples at 9706b76,
                solutions/cloudtrail/cloudtrail_org
  network       aws-samples/automated-multi-account-network at 7e6ea01

No one of the three says how it sits with the others, and four things are taken here:
the trail's Audit and Log Archive accounts are in the Security organizational unit, as
AWS Control Tower places them; the network's admin account is in Infrastructure; the
organizational unit the network is shared with (OrganizationUnitArn, which has no usable
default) is Production, so that AccountA is its one member; and the network's stack is
named `network` and made in us-east-1, with SecondaryRegions at its default.
usage: python3 draw.py <out.json>"""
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
AWS = {"provider": "aws"}
def facts(**f): return dict(AWS, **{k.replace("_", " "): v for k, v in f.items()})
def ou(label, rid, kids, across=None, **f): return box("organization", label, kids, across, rid=rid, facts=facts(type="organizational unit", resource="AWS::Organizations::OrganizationalUnit", **f))
def account(label, kids, across=None, rid="", **f): return box("account", label, kids, across, rid=rid, facts=facts(type="AWS account", resource="AWS::Organizations::Account", **f))
def region(code, kids, across=None): return box("location", code, kids, across, facts=facts(type="region", code=code))
def policy(label, kind, rid, **f): return leaf("policy", label, w=max(22.0, len(label) + 4.0), h=4.0, rid=rid, facts=facts(type=kind, resource="AWS::Organizations::Policy", **f))
def managed(label, kind, rid, resource, w=30.0, **f): return leaf("managed_service", label, w=w, rid=rid, facts=facts(type=kind, resource=resource, **f))

docs = {l: Doc(l) for l in LAYERS}
i = docs["infrastructure"]
PRIMARY, SECONDARY = "us-east-1", ("us-east-2", "us-west-1")   # AWS::Region; SecondaryRegions
REGIONS = (PRIMARY,) + SECONDARY
CIDR = "10.0.0.0/8"                                            # NetworkCidr

# --- cloudtrail_org: sra-cloudtrail-org.yaml, in the management account -----------------
# the trail is made by the Lambda function behind rLambdaCustomResource, not by a resource
trail = managed("sra-org-trail", "organization trail", "management: rLambdaCustomResource", "AWS::CloudTrail::Trail", for_each="every account of the organization")
trail["tags"] = {"events": "S3 and Lambda data events"}
group = managed("sra/sra-org-trail", "log group", "management: rCloudTrailLogGroup", "AWS::Logs::LogGroup", retention="400 days", when="pCreateCloudTrailLogGroup")
maker = leaf("node", "sra-cloudtrail-org", rid="management: rCloudTrailLambdaFunction", facts=facts(type="function", resource="AWS::Lambda::Function"))
management = account("management account", [trail, group, maker], across=False)

# --- sra-cloudtrail-org-kms.yaml, in the Audit account ----------------------------------
key = managed("sra-cloudtrail-org-key", "KMS key", "audit: rOrganizationCloudTrailKey", "AWS::KMS::Key")
key["tags"] = {"rotation": "on"}
key_secret = managed("sra/cloudtrail_org_key_arn", "secret", "audit: rOrganizationCloudTrailKeySecret", "AWS::SecretsManager::Secret")
audit = account("Audit", [key, key_secret], across=False, access="delegated administrator for CloudTrail")

# --- sra-cloudtrail-org-bucket.yaml, in the Log Archive account -------------------------
bucket = leaf("storage", "sra-org-trail-logs", rid="log archive: rOrgTrailBucket", facts=facts(type="object", versioning="on", encryption="customer-managed key", access="private", resource="AWS::S3::Bucket"))
bucket_secret = managed("sra/cloudtrail_org_s3_bucket", "secret", "log archive: rOrgTrailBucketSecret", "AWS::SecretsManager::Secret", w=34.0)
archive = account("Log Archive", [bucket, bucket_secret], across=False)

# --- automated-multi-account-network: admin-account.yaml, once a region -----------------
tgw, admin_regions = {}, []
for r in REGIONS:
    # TransitGateway, and TgwResourceShare, which shares it with the organizational unit
    tgw[r] = leaf("gateway", "network", rid=f"{r}: TransitGateway", facts=facts(type="transit gateway", resource="AWS::EC2::TransitGateway"), tags={"shared with": "Production (TgwResourceShare)", "attachments": "accepted automatically"})
    kids = [tgw[r]]
    if r == PRIMARY:
        # IsPrimaryRegion: the table of the members' addresses, and the function that keeps it
        kids.append(leaf("database", "Network-network", rid="MetadataTable", facts=facts(engine="dynamodb", type="key-value", when="IsPrimaryRegion", resource="AWS::DynamoDB::Table")))
    kids.append(leaf("node", "network helper", rid=f"{r}: HelperFunction", facts=facts(type="function", resource="AWS::Lambda::Function")))
    admin_regions.append(region(r, kids, across=False))
admin = account("network admin account", admin_regions)

# --- member-account.yaml and baselines/ec2-ssm.yaml, by MemberStackSet and ---------------
# BaselineStackSet: once a region in every account of the organizational unit
vpc, member_regions = {}, []
for r in REGIONS:
    # rEc2Instance, in rSecurityGroupEc2Instance: icmp in from the network, anything out
    vm = leaf("node", "instance", w=24.0, rid=f"{r}: rEc2Instance", facts=facts(type="virtual machine", instance_type="t2.micro", resource="AWS::EC2::Instance"))
    vm_group = box("security_group", "instance group", [vm], rid=f"{r}: rSecurityGroupEc2Instance", facts=facts(admits=f"icmp from {CIDR}", resource="AWS::EC2::SecurityGroup"))
    # rSsmVpcEndpoint and the two beside it, in rSecurityGroupVpcEndpoint
    endpoints = leaf("gateway", "ssm endpoints", w=24.0, rid=f"{r}: rSsmVpcEndpoint", facts=facts(type="interface endpoint", listeners="443", resource="AWS::EC2::VPCEndpoint"), tags={"services": "ssm, ssmmessages, ec2messages"})
    ep_group = box("security_group", "endpoint group", [endpoints], rid=f"{r}: rSecurityGroupVpcEndpoint", facts=facts(resource="AWS::EC2::SecurityGroup"))
    # rPrivateSubnet, in the region's first zone
    subnet = box("network", "private subnet", [vm_group, ep_group], rid=f"{r}: rPrivateSubnet", facts=facts(type="subnet", tier="private", resource="AWS::EC2::Subnet"))
    # SubnetsForAzs: a custom resource whose function (AzSubnets.js) makes a subnet in
    # every zone of the region, for the attachment — drawn as what it makes, once
    attach = box("network", "attachment subnet", [], rid=f"{r}: SubnetsForAzs", facts=facts(type="subnet", for_each="availability zone of the region", resource="Custom::AzSubnets"))
    # VPC: its range is given out of the network's by MemberMetadata when the stack is made.
    # MemberStackSet and BaselineStackSet make all of this in every account of the
    # organizational unit, now and as accounts are added (AutoDeployment)
    vpc[r] = box("network", "network", [subnet, attach], rid=f"{r}: VPC", facts=facts(type="VPC", for_each="account in Production", resource="AWS::EC2::VPC"))
    vpc[r]["ends"] = (vm, endpoints)
    member_regions.append(region(r, [vpc[r]]))
member = account("AccountA", member_regions, rid="AccountA")

# --- CloudFormationForAWSOrganizations.yaml ---------------------------------------------
# the three AWS::Organizations::Policy, each drawn in what its TargetIds names
production = ou("Production", "ProductionOU", [policy("DefineTagKeyCase", "tag policy", "TagPolicy", rules="the CostCenter tag is spelled CostCenter"), member], across=False)
infrastructure = ou("Infrastructure", "InfrastructureOU", [admin, production])
security = ou("Security", "SecurityOU", [policy("PreventCloudTrailDisablement", "service control policy", "PreventCloudTrailDisablementSCP", effect="deny", rules="deleting, stopping or changing a trail"), audit, archive], across=False)
leaving = policy("PreventLeavingOrganization", "service control policy", "PreventLeavingOrganizationSCP", effect="deny", rules="organizations:LeaveOrganization")
root = box("organization", "organization root", [box("organization", "", [leaving, management, security], across=False), infrastructure], rid="OrganizationRoot", facts=facts(type="organization", resource="AWS::Organizations::Organization"))
i.size(root)
i.place(root, 4.0, 4.0)
# a box with no name was only a row of the layout
i.e = [e for e in i.e if e["label"] != ""]
for n, e in enumerate(i.e): e["id"] = n; e.pop("ends", None)

for r in REGIONS:
    vm, endpoints = vpc[r]["ends"]
    # rSecurityGroupVpcEndpoint ingress: tcp 443 from the instance's group
    i.line("routes", vm, endpoints, facts={"protocol": "tcp", "port": "443"})
    # TransitGatewayAttachment, across the two accounts
    i.line("network_link", vpc[r], tgw[r], facts={"medium": "transit gateway attachment"})
    # DefaultTgwRoute (AWS::EC2::Route), on the VPC's default route table
    i.line("routes", vpc[r], tgw[r], facts={"destination": CIDR})
# the organization trail delivers every account's events to the bucket in Log Archive and
# to the log group beside it
i.line("routes", trail, bucket, facts={"protocol": "https"})
i.line("routes", trail, group, facts={"protocol": "https"})
for r in SECONDARY:
    # RegionRegistration: a peering to the primary region's gateway, and DefaultTgwRoute
    # (AWS::EC2::TransitGatewayRoute) over it
    i.line("network_link", tgw[r], tgw[PRIMARY], facts={"medium": "transit gateway peering"})
    i.line("routes", tgw[r], tgw[PRIMARY], facts={"destination": CIDR})

ws = {"version": 4, "current": 0, "tabs": [{"name": "aws landing zone", "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
