"""quickstarts/microsoft.compute/vm-simple-linux/main.bicep from Azure/azure-quickstart-templates,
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
NAME = "simple linux vm"
# vm 'Microsoft.Compute/virtualMachines' with networkInterface and publicIPAddress: the
# interface and the address are how the machine is on the subnet, not things of their own.
vm = i.add("node", "simpleLinuxVM", 60, 20, rid="vm", facts={"type": "virtual machine", "instance type": "Standard_D2s_v3", "os": "Ubuntu 20.04", "count": "1", "provider": "azure", "resource": "Microsoft.Compute/virtualMachines"}, tags={"public ip": "simpleLinuxVMPublicIP", "security": "TrustedLaunch"})
# networkSecurityGroup: attached to the interface and to the subnet
nsg = i.box("security_group", "SecGroupNet", [vm], rid="networkSecurityGroup", facts={"provider": "azure", "resource": "Microsoft.Network/networkSecurityGroups"})
# virtualNetwork.properties.subnets[0]
subnet = i.box("network", "Subnet", [nsg], rid="virtualNetwork.properties.subnets[0]", facts={"type": "subnet", "cidr": "10.1.0.0/24", "provider": "azure"})
# virtualNetwork
vnet = i.box("network", "vNet", [subnet], rid="virtualNetwork", facts={"type": "virtual network", "cidr": "10.1.0.0/16", "provider": "azure", "resource": "Microsoft.Network/virtualNetworks"})
# every resource's location is resourceGroup().location
i.box("project", "resource group", [vnet])
net = i.add("external", "internet", 4, 20, w=18.0)
# securityRules 'SSH': inbound Tcp 22 from * allowed; the public address is how it arrives
i.line("routes", net, vm, facts={"protocol": "tcp", "port": "22", "source": "*"})

ws = {"version": 4, "current": 0, "tabs": [{"name": NAME, "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
