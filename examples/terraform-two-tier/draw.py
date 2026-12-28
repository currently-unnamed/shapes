"""The staging web cluster and its database from brikis98/terraform-up-and-running-code
(3rd-edition, 03-terraform-state/file-layout-example/stage), drawn by reading the
Terraform against `shapes --ontology`. usage: python3 twotier.py <out.json>"""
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
i = docs["infrastructure"]
# aws_lb.example (+ listener :80, target group, listener rule "*" -> target group)
alb = i.add("gateway", "terraform-asg-example", 50, 14, rid="aws_lb.example", facts={"type": "application load balancer", "scheme": "http", "listeners": "80", "provider": "aws", "resource": "aws_lb"})
# aws_autoscaling_group.example of aws_launch_configuration.example
asg = i.add("node", "terraform-asg-example", 50, 34, rid="aws_autoscaling_group.example", facts={"type": "auto scaling group", "instance type": "t2.micro", "count": "2 to 10", "provider": "aws", "resource": "aws_autoscaling_group"})
sg_alb = i.box("security_group", "terraform-example-alb", [alb], rid="aws_security_group.alb", facts={"provider": "aws", "resource": "aws_security_group"})
sg_inst = i.box("security_group", "terraform-example-instance", [asg], rid="aws_security_group.instance", facts={"provider": "aws", "resource": "aws_security_group"})
# data.aws_vpc.default — the load balancer's subnets and the group's zones are its subnets
vpc = i.box("network", "default VPC", [sg_alb, sg_inst], rid="data.aws_vpc.default", facts={"type": "vpc", "provider": "aws", "resource": "aws_vpc"})
# aws_db_instance.example: its own state; no VPC, subnet group or security group is named
db = i.add("database", "terraform-up-and-running", 108, 34, rid="aws_db_instance.example", facts={"engine": "mysql", "instance type": "db.t2.micro", "storage": "10 GB", "provider": "aws", "resource": "aws_db_instance"})
i.box("location", "us-east-2", [vpc, db], facts={"type": "region", "code": "us-east-2", "provider": "aws"})
net = i.add("external", "internet", 4, 14, w=18.0)
# aws_security_group.alb ingress; aws_lb_listener.http
i.line("routes", net, alb, facts={"protocol": "http", "port": "80", "source": "0.0.0.0/0"})
# aws_lb_listener_rule.asg -> aws_lb_target_group.asg, port var.server_port (8080)
i.line("routes", alb, asg, facts={"protocol": "http", "port": "8080"})
# aws_security_group.instance ingress: tcp 8080 from 0.0.0.0/0
i.line("routes", net, asg, facts={"protocol": "tcp", "port": "8080", "source": "0.0.0.0/0"})
a = docs["application"]
# user-data.sh: busybox httpd serving index.html on server_port
a.add("service", "hello world web server", 10, 6, w=26.0, facts={"runtime": "busybox httpd"}, refs=[{"layer": "infrastructure", "id": asg["id"]}, {"layer": "infrastructure", "id": alb["id"]}])
ws = {"version": 4, "current": 0, "tabs": [{"name": "stage", "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
