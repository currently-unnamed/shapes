"""RDS_MySQL_With_Read_Replica.yaml from aws-cloudformation/aws-cloudformation-templates,
drawn by reading the template against `shapes --ontology`, with its parameters at their
defaults and both conditions true. usage: python3 draw.py <out.json>"""
import json, sys
LAYERS = ["data", "infrastructure", "ontology", "application", "business"]
class Doc:
    def __init__(s, view): s.view, s.e, s.r = view, [], []
    def add(s, kind, label, x, y, w=30.0, h=5.0, **more):
        e = dict({"id": len(s.e), "kind": kind, "label": label, "x": float(x), "y": float(y), "w": float(w), "h": float(h)}, **more); s.e.append(e); return e
    def box(s, kind, label, inside, pad=4.0, **more):
        x = min(e["x"] for e in inside) - pad; y = min(e["y"] for e in inside) - pad - 1
        r = max(e["x"] + e["w"] for e in inside) + pad; b = max(e["y"] + e["h"] for e in inside) + pad
        return s.add(kind, label, x, y, r - x, b - y, **more)
    def line(s, kind, a, b, **more): s.r.append(dict({"id": len(s.r), "kind": kind, "from": a["id"], "to": b["id"]}, **more))
    def out(s): return {"version": 3, "metadata": {"view": s.view}, "elements": s.e, "relations": s.r, "next_element_id": len(s.e), "next_relation_id": len(s.r)}
docs = {l: Doc(l) for l in LAYERS}
i, a = docs["infrastructure"], docs["application"]
NAME = "rds with read replica"
# MainDB: AWS::RDS::DBInstance — Engine MySQL, DBInstanceClass db.t3.medium, AllocatedStorage 5,
# StorageEncrypted, BackupRetentionPeriod 7, MultiAZ false, PubliclyAccessible false
main = i.add("database", "Master Database", 50, 14, rid="MainDB", facts={"engine": "mysql", "instance type": "db.t3.medium", "storage": "5 GB", "encryption": "at rest", "backup": "7 days", "availability": "single az", "access": "private", "provider": "aws", "resource": "AWS::RDS::DBInstance"})
# DBEC2SecurityGroup: AWS::EC2::SecurityGroup, MainDB's VPCSecurityGroups (Condition IsEC2VPC)
# SecurityGroupIngress: tcp 3306 from EC2SecurityGroup — a parameter (default "default")
# naming a group defined elsewhere. None of its members is in this template, so the rule
# has no caller to be drawn from and is said in the group's admits fact.
i.box("security_group", "DBEC2SecurityGroup", [main], rid="DBEC2SecurityGroup", facts={"admits": "tcp 3306 from the group default", "provider": "aws", "resource": "AWS::EC2::SecurityGroup"})
# ReplicaDB: SourceDBInstanceIdentifier MainDB (Condition EnableReadReplica). The template
# gives it no security group, so it is drawn in none.
replica = i.add("database", "Read Replica Database", 100, 14, rid="ReplicaDB", facts={"engine": "mysql", "instance type": "db.t3.medium", "access": "private", "provider": "aws", "resource": "AWS::RDS::DBInstance"})
i.line("replicates", main, replica, facts={"role": "read replica"})

ws = {"version": 4, "current": 0, "tabs": [{"name": NAME, "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
