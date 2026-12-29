"""Azure/ALZ-Bicep at a4af16a — modules managementGroups, subscriptionPlacement, hubNetworking,
logging, spokeNetworking, vnetPeering, mgDiagSettings and the orchestrations hubPeeredSpoke
and mgDiagSettingsAll — drawn by reading
the Bicep against `shapes --ontology`, its parameters at their defaults.
Three things the defaults leave open are taken as the ALZ deployment flow takes them: the
hub is deployed to a subscription under Connectivity, logging to one under Management, and
the spoke's subscription is placed under Corp.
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
def box(kind, label, kids, across=None, **more): return dict({"kind": kind, "label": label, "kids": kids, "across": across}, **more)
AZ = {"provider": "azure"}
def mg(label, name, kids=(), across=None): return box("organization", label, list(kids), across, rid=name, facts=dict(AZ, type="management group", resource="Microsoft.Management/managementGroups"))
def sub(label, kids): return box("account", label, kids, facts=dict(AZ, type="subscription", resource="Microsoft.Resources/subscriptions"))
def rg(label, kids, across=None): return box("project", label, kids, across, facts=dict(AZ, type="resource group", resource="Microsoft.Resources/resourceGroups"))
def subnet(name, cidr, kids=()): return box("network", name, list(kids), facts=dict(AZ, type="subnet", cidr=cidr))

docs = {l: Doc(l) for l in LAYERS}
i = docs["infrastructure"]

# --- hubNetworking.bicep ---------------------------------------------------------------
# resBastion 'Microsoft.Network/bastionHosts' (Standard), with modBastionPublicIp
bastion = leaf("gateway", "alz-bastion", rid="resBastion", facts=dict(AZ, when="parAzBastionEnabled", type="bastion", scheme="internet-facing", listeners="443", resource="Microsoft.Network/bastionHosts"), tags={"sku": "Standard"})
# resBastionNsg: the four inbound rules whose source is a service tag have no caller here
nsg = box("security_group", "nsg-AzureBastionSubnet", [bastion], rid="resBastionNsg", facts=dict(AZ, resource="Microsoft.Network/networkSecurityGroups", admits="tcp 443 from GatewayManager, tcp 443 from AzureLoadBalancer, 8080 and 5701 from VirtualNetwork", denies="all other inbound, all other outbound"))
# resGateway[0] and [1] 'Microsoft.Network/virtualNetworkGateways', each with its public address
vpn = leaf("gateway", "alz-Vpn-Gateway", rid="resGateway[0]", facts=dict(AZ, when="parVpnGatewayEnabled", type="VPN", resource="Microsoft.Network/virtualNetworkGateways"), tags={"sku": "VpnGw1Az", "vpn type": "RouteBased", "asn": "65515"})
er = leaf("gateway", "alz-ExpressRoute-Gateway", rid="resGateway[1]", facts=dict(AZ, when="parExpressRouteGatewayEnabled", type="ExpressRoute", resource="Microsoft.Network/virtualNetworkGateways"), tags={"sku": "ErGw1Az"})
# resAzureFirewall with resFirewallPolicies: the policy holds no rule by default
fw = leaf("gateway", "alz-azfw", rid="resAzureFirewall", facts=dict(AZ, when="parAzFirewallEnabled", type="firewall", resource="Microsoft.Network/azureFirewalls"), tags={"tier": "Standard", "policy": "alz-azfwpolicy", "threat intel": "Alert", "dns proxy": "on"})
# resHubVnet.properties.subnets, from parSubnets
hub = box("network", "alz-hub", [
    subnet("AzureBastionSubnet", "10.10.15.0/24", [nsg]),
    subnet("GatewaySubnet", "10.10.252.0/24", [vpn, er]),
    subnet("AzureFirewallSubnet", "10.10.254.0/24", [fw]),
    subnet("AzureFirewallManagementSubnet", "10.10.253.0/24"),
], rid="resHubVnet", facts=dict(AZ, type="virtual network", cidr="10.10.0.0/16", resource="Microsoft.Network/virtualNetworks"))
# resDdosProtectionPlan, which the hub's virtual network names
ddos = leaf("managed_service", "alz-ddos-plan", rid="resDdosProtectionPlan", facts=dict(AZ, when="parDdosEnabled", type="DDoS protection plan", resource="Microsoft.Network/ddosProtectionPlans"))
# modPrivateDnsZonesAVM: the private link zones, each linked to the hub's virtual network
dns = leaf("managed_service", "private link DNS zones", rid="modPrivateDnsZonesAVM", facts=dict(AZ, when="parPrivateDnsZonesEnabled", type="private DNS zones", access="private", resource="Microsoft.Network/privateDnsZones"))
# resHubRouteTable (udr-default-azfw, 0.0.0.0/0 to the firewall) is set on no subnet by
# default, and the spoke's table is made only with a next hop given: neither is a route here
hub_rg = rg("hub networking resource group", [hub, box("project", "", [ddos, dns], across=False)])

# --- logging.bicep ---------------------------------------------------------------------
# resLogAnalyticsWorkspace, PerGB2018, 365 days, with Sentinel onboarded
law = leaf("managed_service", "alz-log-analytics", rid="resLogAnalyticsWorkspace", facts=dict(AZ, type="log workspace", tier="PerGB2018", retention="365 days", resource="Microsoft.OperationalInsights/workspaces"), tags={"solutions": "SecurityInsights, ChangeTracking"})
log_rg = rg("logging resource group", [law])

# --- spokeNetworking.bicep, by hubPeeredSpoke.bicep -------------------------------------
# resSpokeVirtualNetwork: no subnet is defined
spoke = box("network", "vnet-spoke", [], rid="resSpokeVirtualNetwork", facts=dict(AZ, type="virtual network", cidr="10.11.0.0/16", resource="Microsoft.Network/virtualNetworks"))
spoke_rg = rg("alz-spoke-networking", [spoke])

# --- managementGroups.bicep; subscriptionPlacement.bicep --------------------------------
# mgDiagSettingsAll.bicep: mgDiagSet, a diagnostic setting on every management group,
# each sending that group's activity log to the workspace — drawn once, in the first
diag = leaf("managed_service", "mgDiagSet", rid="modMgDiagSet", facts=dict(AZ, **{"type": "diagnostic setting", "for each": "management group", "resource": "Microsoft.Insights/diagnosticSettings"}))
tree = mg("Azure Landing Zones", "alz", [
    diag,
    mg("Platform", "alz-platform", [
        mg("Connectivity", "alz-platform-connectivity", [sub("connectivity subscription", [hub_rg])]),
        box("organization", "", [   # not a management group: only to set three small ones in a column
            mg("Management", "alz-platform-management", [sub("management subscription", [log_rg])]),
            mg("Identity", "alz-platform-identity"),
            mg("Security", "alz-platform-security"),
        ], across=False),
    ]),
    mg("Landing Zones", "alz-landingzones", [
        mg("Corp", "alz-landingzones-corp", [sub("landing zone subscription", [spoke_rg])]),
        mg("Online", "alz-landingzones-online"),
    ]),
    mg("Sandbox", "alz-sandbox"),
    mg("Decommissioned", "alz-decommissioned"),
])
i.size(tree)
i.place(tree, 30.0, 4.0)
# a box with no name was only a column of the layout
i.e = [e for e in i.e if e["label"] != ""]
for n, e in enumerate(i.e): e["id"] = n
def at(label): return next(e for e in i.e if e["label"] == label)
bastion, spoke, hub = at("alz-bastion"), at("vnet-spoke"), at("alz-hub")

net = leaf("external", "internet", w=18.0); net.update(id=len(i.e), x=4.0, y=bastion["y"]); i.e.append(net)
cloud = leaf("external", "AzureCloud", w=18.0); cloud.update(id=len(i.e), x=4.0, y=bastion["y"] + 12); i.e.append(cloud)
# resBastionNsg securityRules: AllowHttpsInbound
i.line("routes", net, bastion, facts={"protocol": "tcp", "port": "443", "source": "Internet"})
# AllowSshRdpOutbound to VirtualNetwork, which the peering makes include the spoke
i.line("routes", bastion, spoke, facts={"protocol": "tcp", "port": "22, 3389"})
# AllowAzureCloudOutbound; AllowGetSessionInformation
i.line("routes", bastion, cloud, facts={"protocol": "tcp", "port": "443"})
i.line("routes", bastion, net, facts={"protocol": "tcp", "port": "80"})
# vnetPeering.bicep, twice: hub to spoke and spoke to hub
i.line("network_link", hub, spoke, facts={"medium": "peering"})
i.line("routes", at("mgDiagSet"), at("alz-log-analytics"), facts={"protocol": "https"})
# modPrivateDnsZonesAVM virtualNetworkLinks
i.line("network_link", at("private link DNS zones"), hub, facts={"medium": "virtual network link"})

ws = {"version": 4, "current": 0, "tabs": [{"name": "azure landing zone", "layers": [docs[l].out() for l in LAYERS], "layer": 1}]}
json.dump(ws, open(sys.argv[1], "w"), indent=1)
