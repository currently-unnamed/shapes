"""quickstarts/microsoft.web/web-app-sql-database/main.bicep from Azure/azure-quickstart-templates,
drawn by reading the Bicep against `shapes --ontology`, its parameters at their defaults.
usage: python3 draw.py <out.json>"""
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
NAME = "web app and sql database"
# hostingPlan 'Microsoft.Web/serverfarms': sku F1, capacity 1 — what the site computes on
plan = i.add("node", "hostingplan", 40, 12, rid="hostingPlan", facts={"type": "app service plan", "instance type": "F1", "count": "1", "provider": "azure", "resource": "Microsoft.Web/serverfarms"})
# sqlDatabase 'Microsoft.Sql/servers/databases' on sqlServer (version 12.0): sku Basic, 1 GB
db = i.add("database", "sampledb", 40, 30, rid="sqlDatabase", facts={"engine": "sql server", "version": "12.0", "instance type": "Basic", "storage": "1 GB", "endpoint": "sqlServer.properties.fullyQualifiedDomainName:1433", "provider": "azure", "resource": "Microsoft.Sql/servers/databases"})
i.box("project", "resource group", [plan, db])
azure = i.add("external", "Azure services", 0, 30, w=22.0)
# webSiteConnectionStrings: Data Source=tcp:<sqlServer>,1433
i.line("routes", plan, db, facts={"protocol": "tcp", "port": "1433"})
# allowAllWindowsAzureIps: start and end 0.0.0.0 — any service in Azure may reach the server
i.line("routes", azure, db, facts={"protocol": "tcp", "port": "1433", "source": "AllowAllWindowsAzureIps (0.0.0.0)"})
# website 'Microsoft.Web/sites': serverFarmId hostingPlan
a.add("service", "website", 10, 6, rid="website", refs=[{"layer": "infrastructure", "id": plan["id"]}])

ws = {"version": 4, "current": 0, "tabs": [{"name": NAME, "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
