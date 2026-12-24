-- Custom-room AI. One Lua VM per match. Weapon estimates are imported from the local v2 mod.
local DAMAGE_SCALE = 0.09
local profiles = {
    [0x02E0000000000002]={role="Damage",damage=140,cd=31,speed=200,radius=0.50,range=20}, -- "reaper"
    [0x02E0000000000003]={role="Damage",damage=12,cd=3,speed=200,radius=0.25,range=12}, -- "tracer"
    [0x02E0000000000004]={role="Support",damage=20,cd=12,speed=60,radius=0.25,range=20}, -- "mercy"
    [0x02E0000000000005]={role="Damage",damage=120,cd=47,speed=110,radius=0.25,range=40}, -- "hanzo"
    [0x02E0000000000006]={role="Damage",damage=70,cd=41,speed=70,radius=0.25,range=30}, -- "torbjorn"
    [0x02E0000000000007]={role="Tank",damage=75,cd=56,speed=200,radius=0.60,range=6}, -- "reinhardt"
    [0x02E0000000000008]={role="Damage",damage=120,cd=47,speed=55,radius=0.80,range=35}, -- "pharah"
    [0x02E0000000000009]={role="Tank",damage=6,cd=6,speed=200,radius=0.35,range=8}, -- "winston"
    [0x02E000000000000A]={role="Damage",damage=30,cd=22,speed=200,radius=0.20,range=45}, -- "widowmaker"
    [0x02E0000000000015]={role="Damage",damage=20,cd=8,speed=200,radius=0.25,range=40}, -- "bastion"
    [0x02E0000000000016]={role="Damage",damage=6,cd=6,speed=200,radius=0.30,range=12}, -- "symmetra"
    [0x02E0000000000020]={role="Support",damage=45,cd=25,speed=90,radius=0.25,range=40}, -- "zenyatta"
    [0x02E0000000000029]={role="Damage",damage=28,cd=38,speed=60,radius=0.25,range=30}, -- "genji"
    [0x02E0000000000040]={role="Tank",damage=72,cd=44,speed=200,radius=0.70,range=15}, -- "roadhog"
    [0x02E0000000000042]={role="Damage",damage=70,cd=31,speed=200,radius=0.20,range=35}, -- "cassidy"
    [0x02E0000000000065]={role="Damage",damage=100,cd=47,speed=40,radius=0.60,range=25}, -- "junkrat"
    [0x02E0000000000068]={role="Tank",damage=8,cd=6,speed=200,radius=0.30,range=15}, -- "zarya"
    [0x02E000000000006E]={role="Damage",damage=20,cd=7,speed=200,radius=0.20,range=45}, -- "soldier76"
    [0x02E0000000000079]={role="Support",damage=16,cd=16,speed=60,radius=0.25,range=25}, -- "lucio"
    [0x02E000000000007A]={role="Tank",damage=22,cd=9,speed=200,radius=0.50,range=15}, -- "dva"
    [0x02E00000000000DD]={role="Damage",damage=11,cd=12,speed=200,radius=0.35,range=10}, -- "mei"
    [0x02E000000000012E]={role="Damage",damage=8,cd=6,speed=200,radius=0.20,range=15}, -- "sombra"
    [0x02E000000000012F]={role="Damage",damage=44,cd=31,speed=100,radius=0.50,range=15}, -- "doomfist"
    [0x02E000000000013B]={role="Support",damage=70,cd=50,speed=200,radius=0.20,range=45}, -- "ana"
    [0x02E000000000013E]={role="Tank",damage=10,cd=6,speed=90,radius=0.30,range=40}, -- "orisa"
    [0x02E0000000000195]={role="Support",damage=35,cd=38,speed=200,radius=0.50,range=6}, -- "brigitte"
    [0x02E00000000001A2]={role="Support",damage=5,cd=6,speed=200,radius=0.30,range=20}, -- "moira"
    [0x02E00000000001CA]={role="Tank",damage=8,cd=6,speed=200,radius=0.35,range=12}, -- "wreckingball"
    [0x02E0000000000200]={role="Damage",damage=75,cd=44,speed=200,radius=0.20,range=40}, -- "ashe"
    [0x02E0000000000206]={role="Damage",damage=35,cd=44,speed=60,radius=0.30,range=25}, -- "echo"
    [0x02E0000000000221]={role="Support",damage=24,cd=19,speed=200,radius=0.25,range=30}, -- "baptiste"
    [0x02E000000000023B]={role="Tank",damage=55,cd=41,speed=55,radius=0.35,range=25}, -- "sigma"
}
local levels = {
    [0]={delay=32,lead=0.15,spread=0.044,cd=1.22},
    [1]={delay=19,lead=0.50,spread=0.023,cd=1.10},
    [2]={delay=10,lead=0.85,spread=0.011,cd=1.00},
}
local roster, deployed, announced, cursor = {}, false, false, 0
local function dist(a,b)
    local x,y,z=a[1]-b[1],a[2]-b[2],a[3]-b[3]
    return math.sqrt(x*x+y*y+z*z)
end
local function sight(world,p,q)
    local a={p[1],p[2]+1.15,p[3]}
    local v={q[1]-a[1],q[2]+0.95-a[2],q[3]-a[3]}
    local len=math.sqrt(v[1]^2+v[2]^2+v[3]^2)
    if len<0.01 then return false end
    local ray=world.raycast(a,v,len)
    return not ray.hit or ray.distance>=len-0.05
end
local function deploy(ctx,actions)
    local existing={}
    for _,b in ipairs(ctx.bots) do existing[b.name]=true end
    for _,s in ipairs(ctx.lobby_bots) do
        local name="ORAI-"..s.team.."-"..s.slot
        local w=profiles[s.hero]
        if s.spawn and w then
            roster[name]={slot=s.slot, level=levels[s.difficulty] or levels[1],
                w=w, next_fire=ctx.tick+30, next_heal=0, charge=0, burst=0}
            if not existing[name] then
                actions[#actions+1]={kind="spawn_bot",hero=s.hero,team=s.team,position=s.spawn,name=name}
            end
        end
    end
    deployed=true
end

-- Prefer a visible target. Keep a separate pursuit candidate when no objective exists.
local function targets(ctx,world,b,s)
    local foe,near,ally
    local best,nearest,need=s.w.range+0.001,math.huge,0.18
    for _,group in ipairs({ctx.players,ctx.bots}) do
        for _,a in ipairs(group) do
            if a.alive and a.entity~=b.entity and a.team<=1 then
                local d=dist(b.position,a.position)
                if a.team~=b.team then
                    if d<nearest then near,nearest=a,d end
                    if d<best and sight(world,b.position,a.position) then foe,best=a,d end
                elseif s.w.role=="Support" and d<18 and a.max_health>0 then
                    local missing=1-a.health/a.max_health
                    if missing>need and sight(world,b.position,a.position) then ally,need=a,missing end
                end
            end
        end
    end
    return foe,near,ally
end

local function steer(ctx,b,s,foe,near,ally)
    local p=b.position
    local goal=ctx.objective or (near and near.position) or p
    local angle=(s.slot%6)*1.0472+b.team*0.54
    local radius=1.65+0.65*(s.slot%3)
    local dest={goal[1]+radius*math.cos(angle),goal[2],goal[3]+radius*math.sin(angle)}
    if foe and (not ctx.objective or dist(p,goal)<8 or s.w.range<9) then
        local q=foe.position
        local dx,dz=p[1]-q[1],p[3]-q[3]
        local len=math.max(0.1,math.sqrt(dx*dx+dz*dz))
        local gap=math.min(s.w.range*0.58, s.w.role=="Tank" and 4 or 10)
        if len<gap*0.60 or not ctx.objective or s.w.range<9 then
            local offset=(s.slot%3-1)*1.6
            dest={q[1]+(gap*dx+offset*dz)/len,q[2],q[3]+(gap*dz-offset*dx)/len}
        end
    end
    -- Keep a route stable while the cart or target barely moves.
    if not s.dest or dist(s.dest,dest)>1.4 then s.dest=dest end
    return {kind="navigate_bot", entity=b.entity, destination=s.dest,
        aim=(ally or foe) and (ally or foe).position or s.dest}
end

local function think(ctx,world,b,s,actions)
    local now=ctx.tick
    if s.entity~=b.entity then
        s.entity=b.entity
        s.target,s.dest=nil,nil
        s.charge,s.burst=0,0
        s.next_fire=now+s.level.delay
    end
    local foe,near,ally=targets(ctx,world,b,s)
    actions[#actions+1]=steer(ctx,b,s,foe,near,ally)
    if ally and now>=s.next_heal then
        actions[#actions+1]={kind="heal",entity=ally.entity,amount=now<s.burst and 16 or 8}
        s.next_heal=now+32
        s.charge=s.charge+3
    end
    if not foe then s.target=nil return end
    if s.target~=foe.entity then
        s.target=foe.entity
        s.next_fire=math.max(s.next_fire,now+s.level.delay)
    end
end
local function shoot(ctx,world,b,s,t,actions)
    if not t or not t.alive or t.team==b.team then s.target=nil return end
    local p,q,w=b.position,t.position,s.w
    local d=dist(p,q)
    if d>w.range or not sight(world,p,q) then s.target=nil return end
    local flight=math.min(0.55,d/w.speed)*s.level.lead
    local err=d*s.level.spread*math.sin(ctx.tick*1.37+b.entity)
    local v=t.velocity
    local dir={q[1]-p[1]+v[1]*flight+err,q[2]-p[2]-0.2+v[2]*flight,q[3]-p[3]+v[3]*flight-err*0.7}
    actions[#actions+1]={kind="spawn_projectile",source=b.entity,origin={p[1],p[2]+1.15,p[3]},
        direction=dir,speed=w.speed,damage=w.damage*DAMAGE_SCALE,radius=w.radius,gravity=0}
    local delay=math.max(2,math.floor(w.cd*s.level.cd*(ctx.tick<s.burst and 0.75 or 1)+0.5))
    s.next_fire=ctx.tick+delay
    s.charge=s.charge+delay/16
end
return {
    abi=2, info={name="ORPHEUS Squad AI",version="3.0.0",author="local"},
    rules={friendly_fire=false},
    on_tick=function(ctx,dt,world)
        local actions={}
        if not ctx.lobby_bots or #ctx.lobby_bots==0 then return actions end
        if ctx.phase and ctx.phase~="ACTIVE" and ctx.phase~="UNLOCK" then return actions end
        if not deployed then
            for _,p in ipairs(ctx.players) do
                if p.alive and p.team<=1 then deploy(ctx,actions) break end
            end
            return actions
        end
        local actors,list={},{}
        for _,p in ipairs(ctx.players) do actors[p.entity]=p end
        for _,b in ipairs(ctx.bots) do
            actors[b.entity]=b
            if roster[b.name] and b.alive then list[#list+1]=b end
        end
        if not announced then
            actions[#actions+1]={kind="broadcast_chat",text="[AI3] Bots ready: "..#list.."/"..#ctx.lobby_bots}
            announced=true
        end
        if #list==0 then return actions end
        -- Rotate decisions to stay below the VM instruction cap. Weapon timers run every tick.
        cursor=cursor%#list+1
        local current=list[cursor]
        think(ctx,world,current,roster[current.name],actions)
        for _,b in ipairs(list) do
            local s=roster[b.name]
            if s.entity==b.entity then
                if s.charge>=100 then
                    s.charge,s.burst=0,ctx.tick+250
                    if s.w.role=="Tank" then actions[#actions+1]={kind="heal",entity=b.entity,amount=45} end
                end
                if s.target and ctx.tick>=s.next_fire then shoot(ctx,world,b,s,actors[s.target],actions) end
            end
        end
        return actions
    end,
}

