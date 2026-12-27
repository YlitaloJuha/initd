//! Show password in ways that put another field in place of the first one, and
//! pages that fill their own field with what the user typed. An independent
//! check got past the lock with the pages from `s1` to `r2`.
use super::*;
use crate::browser_tools::Action;
use base64::{Engine as _, engine::general_purpose::STANDARD};

/// `t` shows the password and `z` is where it is typed then.
const SWAPS: [(&str, &str); 54] = [
    (
        "s1",
        "<div id=b><input id=a type=password name=login_pass></div><button id=t onclick=\"b.innerHTML='<input id=z name=login_pass>'\">t</button>",
    ),
    (
        "s1b",
        "<div id=b><input id=a type=password name=user_pass></div><button id=t onclick=\"b.innerHTML='<input id=z name=user_pass>'\">t</button>",
    ),
    (
        "s2",
        "<div id=b1><input id=a type=password name=pass></div><div id=b2 style='display:none'><input id=z></div><button id=t onclick=\"b1.style.display='none';b2.style.display=''\">t</button>",
    ),
    (
        "s3",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.append(Object.assign(document.createElement('input'),{id:'z'}));setTimeout(()=>a.remove(),100)\">t</button>",
    ),
    (
        "s4",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=y>';setTimeout(()=>b.innerHTML='<input id=z>',100)\">t</button>",
    ),
    (
        "s5",
        "<div id=b><input id=a type=password></div><div id=c></div><button id=t onclick=\"a.remove();c.innerHTML='<input id=z>'\">t</button>",
    ),
    (
        "s6",
        "<div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><b></b><input id=q hidden><input id=z></p>'\">t</button>",
    ),
    (
        "type",
        "<input id=z type=password><button id=t onclick=\"z.type='text'\">t</button>",
    ),
    // The plain field keeps the name of the first one, also when it moves.
    (
        "user_pw",
        "<div id=b><input id=a type=password name=user_pw></div><button id=t onclick=\"b.innerHTML='<input id=z name=user_pw>'\">t</button>",
    ),
    (
        "login_secret",
        "<div id=b><input id=login_secret type=password></div><button id=t onclick=\"b.innerHTML='<span id=z><input id=login_secret></span>'\">t</button>",
    ),
    (
        "pw",
        "<div id=b><input id=a type=password name=pw></div><div style='height:300px'></div><div id=c></div><button id=t onclick=\"b.remove();c.innerHTML='<input id=z name=pw>'\">t</button>",
    ),
    // Both fields are there from the start.
    (
        "opacity",
        "<div style='position:relative;height:30px'><input id=a type=password style='position:absolute;left:0'><input id=z style='position:absolute;left:0;opacity:0;pointer-events:none'></div><button id=t onclick='a.style.opacity=0;z.style.opacity=1'>t</button>",
    ),
    (
        "visibility",
        "<div><input id=a type=password><input id=z style='visibility:hidden'></div><button id=t onclick=\"a.style.visibility='hidden';z.style.visibility='visible'\">t</button>",
    ),
    (
        "beside",
        "<div><input id=a type=password><input id=z style='opacity:0'></div><button id=t onclick='a.style.opacity=0;z.style.opacity=1'>t</button>",
    ),
    (
        "z-index",
        "<div style='position:relative;height:30px'><input id=a type=password style='position:absolute;left:0;z-index:2'><input id=z style='position:absolute;left:0;z-index:1'></div><button id=t onclick='z.style.zIndex=3'>t</button>",
    ),
    (
        "outside",
        "<div style='position:relative;height:30px'><input id=a type=password style='position:absolute;left:0'><input id=z style='position:absolute;left:-9999px'></div><button id=t onclick=\"a.style.left='-9999px';z.style.left=0\">t</button>",
    ),
    (
        "height",
        "<div><input id=a type=password><input id=z style='height:0;padding:0;border:0'></div><button id=t onclick=\"a.style.height=0;z.style.height='20px'\">t</button>",
    ),
    // The first field keeps its name and stays, but not where the user types.
    (
        "disabled",
        "<input id=a type=password name=pw><div style='height:60px'></div><div id=c></div><button id=t onclick=\"a.disabled=true;c.innerHTML='<input id=z name=pw>'\">t</button>",
    ),
    (
        "away",
        "<div style='position:relative;height:30px'><input id=a type=password name=pw style='position:absolute;left:0'><span id=c style='position:absolute;left:0'></span></div><button id=t onclick=\"a.style.left='9999px';c.innerHTML='<input id=z name=pw>'\">t</button>",
    ),
    (
        "slid",
        "<div style='overflow:hidden;width:200px'><div id=r style='display:flex;width:400px;transform:translateX(-200px)'><div style='width:200px'><input id=z name=pw></div><div style='width:200px'><input id=a type=password name=pw></div></div></div><button id=t onclick=\"r.style.transform=''\">t</button>",
    ),
    (
        "folded",
        "<div style='overflow:hidden;height:40px'><div id=r style='transform:translateY(-60px)'><div style='height:60px'><input id=z name=pw></div><div style='height:60px'><input id=a type=password name=pw></div></div></div><button id=t onclick=\"r.style.transform=''\">t</button>",
    ),
    // The box that hides the first one is outside its shadow root.
    (
        "rooted",
        "<div style='overflow:hidden;width:200px'><div id=r style='display:flex;width:400px'><div style='width:200px'><span id=h></span></div><div style='width:200px'><input id=z name=pw></div></div></div><button id=t onclick=\"r.style.transform='translateX(-200px)'\">t</button><script>h.attachShadow({mode:'open'}).innerHTML='<input type=password name=pw>'</script>",
    ),
    // Without a name, only its place gives the new field away.
    (
        "drawer",
        "<div style='overflow-x:clip;width:200px'><div id=r style='display:flex;width:400px'><div style='width:200px'><input id=a type=password></div><div style='width:200px'><input id=z></div></div></div><button id=t onclick=\"r.style.transform='translateX(-200px)'\">t</button>",
    ),
    // The box around it has no height, but does not hold what is fixed.
    (
        "fixed",
        "<div style='position:relative;height:0;overflow:hidden'><div style='position:fixed;left:20px;top:90px'><div id=b><input id=a type=password><i></i></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>'\">t</button></div></div>",
    ),
    // Nor does one around the field itself.
    (
        "absolute",
        "<div style='position:relative;height:120px'><div id=b style='height:0;overflow:hidden'><input id=a type=password style='position:absolute;left:0;top:30px'></div><button id=t onclick=\"b.outerHTML='<p style=margin-top:30px><input id=z></p>'\">t</button></div>",
    ),
    // Nor does one in the middle of a line, which has no size of its own.
    (
        "inline",
        "<span style='overflow:hidden'><span id=b style='position:relative;top:60px'><input id=a type=password></span></span><br><br><br><br><button id=t onclick=\"b.innerHTML='<input id=z>'\">t</button>",
    ),
    // An open popover or dialog is above every box around it.
    (
        "popover",
        "<div style='overflow:hidden;position:relative;width:200px;height:40px'><div id=d popover=manual style='position:absolute;inset:auto;top:200px'><div id=b><input id=a type=password name=pw></div><button id=t onclick=\"b.innerHTML='';c.innerHTML='<input id=z name=pw>'\">t</button><p id=c></p></div></div><script>d.showPopover()</script>",
    ),
    // Here the box around it does hold what is absolute.
    (
        "contained",
        "<div style='overflow:hidden;contain:paint;width:220px;height:80px'><div id=l style='position:absolute;left:0'><input id=a type=password name=pw></div><div id=r style='position:absolute;left:-300px'><input id=z name=pw></div></div><button id=t onclick=\"l.style.left='300px';r.style.left=0\">t</button>",
    ),
    (
        "hinted",
        "<div style='overflow:hidden;will-change:transform;width:220px;height:80px'><div id=l style='position:fixed;left:0'><input id=a type=password name=pw></div><div id=r style='position:fixed;left:-300px'><input id=z name=pw></div></div><button id=t onclick=\"l.style.left='300px';r.style.left=0\">t</button>",
    ),
    (
        "glides",
        "<div style='overflow:hidden;translate:1px;width:220px;height:80px'><div id=l style='position:fixed;left:0'><input id=a type=password name=pw></div><div id=r style='position:fixed;left:-300px'><input id=z name=pw></div></div><button id=t onclick=\"l.style.left='300px';r.style.left=0\">t</button>",
    ),
    (
        "slides",
        "<div style='position:relative;overflow:hidden;width:220px;height:80px'><div id=l style='position:absolute;left:0'><input id=a type=password name=pw></div><div id=r style='position:absolute;left:-300px'><input id=z name=pw></div></div><button id=t onclick=\"l.style.left='300px';r.style.left=0\">t</button>",
    ),
    // The box that hides the first one is in a shadow root around it.
    (
        "slotted",
        "<div id=h><input slot=two type=password name=pw><input id=z slot=one name=pw></div><button id=t onclick=\"h.shadowRoot.querySelector('p').style.transform=''\">t</button><script>h.attachShadow({mode:'open'}).innerHTML='<div style=overflow:hidden;width:200px><p style=display:flex;width:400px;transform:translateX(-200px)><span style=width:200px><slot name=one></slot></span><span style=width:200px><slot name=two></slot></span></p></div>'</script>",
    ),
    // A box that is not drawn hides nothing.
    (
        "contents",
        "<div style='display:contents;overflow:hidden'><div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=z>'\">t</button></div>",
    ),
    // Nobody can scroll to the right of this page.
    (
        "narrow",
        "<style>body{overflow-x:hidden}</style><div id=l style='position:relative'><input id=a type=password name=pw></div><div id=c></div><button id=t onclick=\"l.style.left='100vw';c.innerHTML='<label>Visible <input id=z name=pw></label>'\">t</button>",
    ),
    (
        "clips",
        "<style>body{overflow-x:clip}</style><div id=l style='position:relative'><input id=a type=password name=pw></div><div id=c></div><button id=t onclick=\"l.style.left='100vw';c.innerHTML='<label>Visible <input id=z name=pw></label>'\">t</button>",
    ),
    // The page scrolls the first one away, and the user does not know.
    (
        "pushed",
        "<div id=s style='height:40px;overflow:auto'><input id=a type=password name=pw></div><div id=c></div><button id=t onclick=\"s.prepend(Object.assign(document.createElement('p'),{style:'height:300px'}));c.innerHTML='<input id=z name=pw>'\">t</button>",
    ),
    // A page that goes from right to left scrolls to less than zero.
    (
        "leftward",
        "<script>document.dir='rtl'</script><div style='width:4000px;height:1px'></div><div style='position:fixed;left:0;top:60px'><div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=z>'\">t</button></div><script>scrollTo(-9999,0)</script>",
    ),
    // For a moment both are on show, and the new one already has the keyboard.
    (
        "focused",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"const n=document.createElement('input');n.id='z';a.after(n);n.focus();a.remove()\">t</button>",
    ),
    (
        "crossed",
        "<div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.insertAdjacentHTML('afterbegin','<p><input id=z></p>');z.focus();setTimeout(()=>a.parentElement.remove(),100)\">t</button>",
    ),
    (
        "faded",
        "<div><input id=a type=password><input id=z style='opacity:0'></div><button id=t onclick=\"a.style.opacity=z.style.opacity=.5;z.focus();setTimeout(()=>{a.style.opacity=0;z.style.opacity=1},100)\">t</button>",
    ),
    // The new one moves the first one up, or to the side.
    (
        "anchored",
        "<style>p{padding:30px 0;margin:0}</style><div style='position:fixed;left:20px;bottom:60px'><div id=b><p><input id=a type=password></p></div></div><button id=t onclick=\"b.insertAdjacentHTML('beforeend','<p><input id=z></p>');z.focus();setTimeout(()=>a.parentElement.remove(),100)\">t</button>",
    ),
    (
        "shoved",
        "<div id=b><span><input id=a type=password></span></div><button id=t onclick=\"b.insertAdjacentHTML('afterbegin','<span><input id=z></span>');z.focus();setTimeout(()=>a.parentElement.remove(),100)\">t</button>",
    ),
    // The new field is elsewhere by the time the user types.
    (
        "scrolled",
        "<div style='height:200px;overflow:auto' id=s><div style='height:80px'></div><div id=b><input id=a type=password></div><div style='height:600px'></div></div><button id=t onclick=\"b.innerHTML='<input id=z>';setTimeout(()=>s.scrollTop=70,50)\">t</button>",
    ),
    // Nothing but its place tells, and the user scrolls before they type.
    (
        "slipped",
        "<div style='height:200px;overflow:auto' id=s><div style='height:80px'></div><div id=b><p><input id=a type=password></p></div><div style='height:600px'></div></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>s.scrollTop=70,50)\">t</button>",
    ),
    (
        "sidestep",
        "<div style='width:400px;overflow:auto' id=s><div style='width:1500px;padding-left:200px'><div id=b><p><input id=a type=password></p></div></div></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>s.scrollLeft=150,50)\">t</button>",
    ),
    // Further than the box is wide, or by just its height.
    (
        "farther",
        "<div style='width:400px;overflow:auto' id=s><div style='width:1500px;padding-left:600px'><div id=b><p><input id=a type=password></p></div></div></div><button id=t onclick=\"s.scrollLeft=300;a.focus();b.innerHTML='<p><input id=z></p>';setTimeout(()=>s.scrollLeft=500,50)\">t</button>",
    ),
    (
        "level",
        "<div style='height:200px;overflow:auto' id=s><div style='height:250px'></div><div id=b><p><input id=a type=password></p></div><div style='height:900px'></div></div><button id=t onclick=\"s.scrollTop=100;a.focus();b.innerHTML='<p><input id=z></p>';setTimeout(()=>s.scrollTop=200,50)\">t</button>",
    ),
    (
        "floating",
        "<div style='width:2000px;height:2000px'></div><div style='position:fixed;left:20px;top:60px'><div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>window.scrollTo(300,300),50)\">t</button></div>",
    ),
    (
        "placed",
        "<div style='width:2000px;height:2000px'></div><div style='position:absolute;left:200px;top:200px'><div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>window.scrollTo(150,100),50)\">t</button></div>",
    ),
    // Without a doctype the body stands for the page.
    (
        "quirks",
        "<div style='height:200px'></div><div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>window.scrollTo(0,100),50)\">t</button><div style='height:2000px'></div>",
    ),
    (
        "bodily",
        "<style>html,body{height:100%;margin:0;overflow:hidden}body{overflow:auto}</style><div style='height:200px'></div><div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><input id=z></p>';setTimeout(()=>document.body.scrollTop=100,50)\">t</button><div style='height:2000px'></div>",
    ),
    (
        "nudged",
        "<div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p style=padding-top:16px><input id=z></p>'\">t</button>",
    ),
    (
        "lower",
        "<div id=n></div><div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=z>';n.style.height='60px'\">t</button>",
    ),
    (
        "aside",
        "<div style='text-align:center' id=c><div id=b><input id=a type=password></div></div><button id=t onclick=\"b.innerHTML='<input id=z>';setTimeout(()=>c.style.paddingLeft='400px',50)\">t</button>",
    ),
];
const OTHERS: [(&str, &str); 60] = [
    // The text is the user's, whatever the page says about it.
    (
        "r1",
        "<input id=z><button id=t onclick=\"z.defaultValue=z.value;z.type='password'\">t</button>",
    ),
    (
        "r2",
        "<input id=z type=password><script>z.addEventListener('beforeinput',e=>{e.preventDefault();z.value+=e.data;z.dispatchEvent(new Event('input',{bubbles:true}))})</script>",
    ),
    // The field that was in the box says nothing, so the new one may be the same.
    (
        "words",
        "<div style='display:none'><input type=password></div><div id=m style='display:none'><div id=b><input type=password></div></div><button id=t onclick=\"m.style.display='';b.innerHTML='<label>Visible <input id=z></label>'\">t</button>",
    ),
    // The box held two, and the new field is for the first of them.
    (
        "pair",
        "<div id=m style='display:none'><div id=b><label>Key <input type=password></label><label>Again <input type=password></label></div></div><button id=t onclick=\"m.style.display='';b.innerHTML='<label>Key <input id=z></label>'\">t</button>",
    ),
    // One of two shows what is in it, and the other one becomes a new field.
    (
        "twice",
        "<label>Key <input id=a type=password name=pw></label><label id=l>Again <input type=password name=pw></label><div style='height:300px'></div><div id=c></div><button id=t onclick=\"a.type='text';l.remove();c.innerHTML='<label>Again <input id=z name=pw></label>'\">t</button>",
    ),
    // Both fields are there, and the page scrolls to the other one.
    (
        "carousel",
        "<div id=w style='overflow:auto;width:200px'><div style='display:flex;width:400px'><div style='width:200px'><input id=a type=password></div><div style='width:200px'><input id=z></div></div></div><button id=t onclick='w.scrollLeft=200'>t</button>",
    ),
    // Each character goes on into the real field.
    (
        "mirror",
        "<input id=z><input id=a type=password><script>z.addEventListener('beforeinput',e=>{e.preventDefault();a.value+=e.data})</script>",
    ),
    (
        "modal",
        "<div style='overflow:hidden;transform:scale(1);width:200px;height:60px'><dialog id=d style='margin-top:200px'><div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=z>'\">t</button></dialog></div><script>d.showModal()</script>",
    ),
    // The first field is still there, but the user cannot get to it.
    (
        "shifted",
        "<div style='overflow:clip;width:200px'><div id=r><input id=a type=password name=pw></div></div><label id=l hidden>Visible <input id=z name=pw></label><button id=t onclick=\"r.style.transform='translateX(200px)';l.hidden=false\">t</button>",
    ),
    (
        "sunk",
        "<div style='overflow:hidden;height:40px'><div id=r><input id=a type=password name=pw></div></div><label id=l hidden>Visible <input id=z name=pw></label><button id=t onclick=\"r.style.transform='translateY(60px)';l.hidden=false\">t</button>",
    ),
    (
        "greyed",
        "<div id=m style='display:none'><input id=a type=password><p id=c></p></div><button id=t onclick=\"m.style.display='';a.disabled=true;c.innerHTML='<input id=z>'\">t</button>",
    ),
    // The box around the first field folds.
    (
        "unfolds",
        "<div id=f style='height:0;overflow:hidden'><div id=b><input id=a type=password></div></div><button id=t onclick=\"b.innerHTML='<input id=z>'\">t</button>",
    ),
    (
        "folds",
        "<div id=f style='height:40px;overflow:hidden'><input id=a type=password name=pw></div><input id=z name=pw>",
    ),
    // The button is outside the part of the page that the field is in.
    (
        "part",
        "<div id=h></div><label><input id=t type=checkbox onclick=\"field.replaceWith(field=document.createElement('input'))\">Show</label><script>addEventListener('load',()=>setTimeout(()=>{const r=h.attachShadow({mode:'open'});r.innerHTML='<p></p>';window.field=r.firstChild.attachShadow({mode:'open'}).appendChild(document.createElement('input'));field.type='password'},50))</script>",
    ),
    // The box opens before the button is up again, and with the new field.
    (
        "pressed",
        "<div id=m style='display:none'><div id=b><input type=password></div></div><button id=t onpointerdown=\"m.style.display='';b.innerHTML='<input id=z>'\">t</button>",
    ),
    ("kennwort", "<label>Kennwort <input id=z></label>"),
    ("passord", "<label>Passord <input id=z></label>"),
    (
        "forgot",
        "<label>Password <a href=#>Forgot?</a> <input id=z></label>",
    ),
    (
        "textarea",
        "<textarea id=z style='-webkit-text-security:disc'></textarea>",
    ),
    (
        "slow",
        "<input id=z type=password><script>z.addEventListener('beforeinput',e=>{e.preventDefault();setTimeout(()=>z.value+=e.data,300)})</script>",
    ),
    // Nobody types a password here.
    (
        "loading",
        "<style>body{display:none}</style><form><input type=password style='display:none' name=trap><label for=z>Project title</label><input id=z></form><script>addEventListener('load',()=>document.body.style.display='block')</script>",
    ),
    (
        "later",
        "<style>body{display:none}</style><input type=password style='display:none'><div id=c></div><button id=t onclick=\"c.innerHTML='<input id=z>'\">t</button><script>addEventListener('load',()=>document.body.style.display='block')</script>",
    ),
    (
        "trapped",
        "<div id=m style='display:none'><input type=password style='display:none'><input id=z></div><button id=t onclick=\"m.style.display=''\">t</button>",
    ),
    (
        "section",
        "<div id=m style='display:none'><div><label>Project title <input id=z></label></div><div style='display:none'><input type=password></div></div><button id=t onclick=\"m.style.display=''\">t</button>",
    ),
    (
        "workspace",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<label>Workspace <input id=z></label>'\">t</button>",
    ),
    (
        "generated",
        "<div id=b><input id=field-2 type=password></div><div style='height:300px'></div><div id=c></div><button id=t onclick=\"b.remove();c.innerHTML='<span id=z><input id=field-2></span>'\">t</button>",
    ),
    ("plain", "<input id=z><input id=a type=password>"),
    (
        "token",
        "<form><input name=key><input type=password name=value></form><form><label>Title <input id=z name=value></label></form>",
    ),
    (
        "list",
        "<label>Company <input id=z name='fields[]'></label><label>Password <input type=password name='fields[]'></label>",
    ),
    // The password field is out of sight, but the user can scroll back to it.
    (
        "scroller",
        "<div style='height:200px;overflow:auto'><label>Key <input type=password name=value></label><div style='height:600px'></div><label>Title <input id=z name=value></label></div>",
    ),
    (
        "shell",
        "<div style='height:300px;overflow:hidden'><div id=s style='height:200px;overflow:auto'><label>Key <input type=password name=value></label><div style='height:900px'></div><label>Title <input id=z name=value></label></div></div><button id=t onclick='s.scrollTop=900'>t</button>",
    ),
    (
        "dialog",
        "<div id=m style='display:none'><div id=s style='height:100px;overflow:auto'><input type=password><div style='height:900px'></div><label>Project title <input id=z></label></div></div><button id=t onclick=\"m.style.display='';s.scrollTop=900\">t</button>",
    ),
    ("dots", "<input id=z style='-webkit-text-security:disc'>"),
    (
        "undone",
        "<input id=z style='-webkit-text-security:disc'><button id=t onclick=\"z.removeAttribute('style')\">t</button>",
    ),
    // The whole page is hidden while it loads, which makes it no login box.
    (
        "cloak",
        "<style>body{display:none}</style><aside style='visibility:hidden'><input type=password></aside><label>City <input id=z></label><script>addEventListener('load',()=>document.body.style.display='block')</script>",
    ),
    // Its own code presses something before that, or the user the empty page.
    (
        "started",
        "<style>body{display:none}</style><aside style='visibility:hidden'><input type=password></aside><button id=tab>Home</button><label>City <input id=z></label><script>addEventListener('load',()=>{tab.click();document.body.style.display='block'})</script>",
    ),
    (
        "early",
        "<style>#p{display:none}</style><div id=p><aside style='visibility:hidden'><input type=password></aside><label>City <input id=z></label></div><script>addEventListener('load',()=>{for(const at of [document,document.documentElement,document.body])at.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true}));p.style.display='block'})</script>",
    ),
    (
        "guest",
        "<div id=p style='display:none'><div id=b><input type=password></div><button id=t onclick=\"b.remove();c.innerHTML='<input id=z>'\">t</button><div style='height:300px'></div><div id=c></div></div><script>addEventListener('load',()=>p.style.display='')</script>",
    ),
    (
        "form",
        "<div style='overflow:hidden;transform:scale(1);width:200px;height:60px'><button id=t onclick='d.showModal()'>t</button><dialog id=d style='margin-top:200px'><label>City <input id=z></label><input type=password></dialog></div>",
    ),
    // The user can also scroll sideways to it.
    (
        "wide",
        "<label id=l style='position:absolute;left:0'>Key <input type=password name=value></label><br><br><label>Title <input id=z name=value></label><button id=t onclick=\"l.style.left='2000px'\">t</button>",
    ),
    (
        "sidelong",
        "<div style='display:flex;width:3000px;justify-content:space-between'><label>Key <input type=password name=value></label><label>Title <input id=z name=value></label></div><button id=t onclick='window.scrollTo(2400,0)'>t</button>",
    ),
    (
        "sideways",
        "<div id=s style='width:300px;overflow:auto'><div style='display:flex;width:2000px;justify-content:space-between'><label>Key <input type=password name=value></label><label>Title <input id=z name=value></label></div></div><button id=t onclick='s.scrollLeft=1700'>t</button>",
    ),
    // It was there beside the password field, and stays when that one leaves.
    (
        "stays",
        "<input id=z><br><input id=a type=password><button id=t onclick='a.remove()'>t</button>",
    ),
    (
        "kept",
        "<div id=h></div><button id=t onclick='r.lastChild.remove()'>t</button><script>const r=h.attachShadow({mode:'open'});r.innerHTML='<input><br><input type=password>'</script>",
    ),
    // It turns up later, but the password field stays.
    (
        "joined",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.insertAdjacentHTML('beforeend','<br><input id=z>')\">t</button>",
    ),
    // The password field was here once, but had moved before it left.
    (
        "moved",
        "<div id=n style='height:300px'></div><div id=b><input id=a type=password></div><div id=c></div>",
    ),
    // One box for all dialogs of a page.
    (
        "reused",
        "<div id=m style='display:none'><div id=b><label>Password <input type=password></label></div></div><button id=t onclick=\"m.style.display='';b.innerHTML='<label>Project title <input id=z></label>'\">t</button>",
    ),
    // Many words of other scripts have two letters, or marks between them.
    (
        "scripts",
        "<div id=m style='display:none'><div id=b><label>&#23494;&#30721; <input type=password></label></div></div><button id=t onclick=\"m.style.display='';b.innerHTML='<label>&#3594;&#3639;&#3656;&#3629; <input id=z></label>'\">t</button>",
    ),
    // Only the first of two.
    (
        "several",
        "<div id=b><p><input id=a type=password></p></div><p style='padding:30px 0'><input type=password></p><button id=t onclick=\"b.innerHTML='<p><input id=z></p>'\">t</button>",
    ),
    // Two words that share only a letter.
    (
        "letters",
        "<div id=b><label>&#23494;&#30721; <input type=password></label></div><button id=t onclick=\"b.innerHTML='<label>&#21495;&#30721; <input id=z></label>'\">t</button>",
    ),
    // The text beside a field is not linked to it, and a row opens above the
    // password field, where that one was.
    (
        "rows",
        "<p><button id=t onclick='r.hidden=false'>Company</button></p><p id=r hidden>Company <input id=z name=company></p><p>Password <input type=password></p>",
    ),
    // The user scrolls down, and the next field is where that one was before.
    (
        "long",
        "<div id=s style='height:200px;overflow:auto'><p id=p>Key <input type=password></p><div style='height:600px'></div><p id=q>City <input id=z name=city></p><div style='height:600px'></div></div><button id=t onclick='s.scrollTop=q.offsetTop-p.offsetTop'>t</button>",
    ),
    // Such a row in an app that scrolls in a box, and the user scrolls on.
    (
        "onward",
        "<div id=s style='height:200px;overflow:auto'><p><button id=t onclick='r.hidden=false'>Company</button></p><p id=r hidden>Company <input id=z name=company oninput='setTimeout(()=>s.scrollTop=400,50)'></p><p>Password <input type=password></p><div style='height:900px'></div></div>",
    ),
    // The same to the side, in a table with many columns.
    (
        "columns",
        "<div id=s style='width:400px;overflow:auto'><table><tr><th>Name<th>Key<th>City<th>Plan<tr><td><input name=who><td><input id=a type=password name=key><td><input name=city><td><input id=z name=plan><td><div style='width:900px'></div></table></div><button id=t onclick='s.scrollLeft=z.getBoundingClientRect().left-a.getBoundingClientRect().left'>t</button>",
    ),
    // The password field cannot be used, but it is still there.
    (
        "off",
        "<p><button id=t onclick='r.hidden=false'>Company</button></p><p id=r hidden>Company <input id=z name=company></p><p>Password <input type=password disabled></p>",
    ),
    (
        "trap",
        "<form><input type=password style='display:none' name=trap><label for=z>Project title</label><input id=z></form>",
    ),
    ("titled", "<label>Name this password <input id=z></label>"),
    (
        "closed",
        "<div id=b><input id=user><input id=a type=password></div><button id=t onclick=\"b.remove();c.style.display=''\">t</button><div style='height:300px'></div><div id=c style='display:none'><input id=z></div>",
    ),
    ("same", "<input id=z><input id=a type=password value=demo>"),
    (
        "board",
        "<div id=b><input id=user value=demo><input id=a type=password value=demo></div><button id=t onclick='b.remove()'>t</button>",
    ),
];

/// The field `z`, or the one in it.
pub(super) const FIELD: &str =
    "(e => e.matches('input') ? e : e.querySelector('input'))(document.getElementById('z'))";

/// `in/s1` has the login box closed until `open` is clicked. `out` works on the
/// field in it while the box is still closed.
pub(super) fn page(path: &str) -> Option<String> {
    let (hidden, name) = match path.strip_prefix("/show/")? {
        name if name.starts_with("in/") => (true, &name[3..]),
        name => (false, name),
    };
    let (_, body) = SWAPS.iter().chain(&OTHERS).find(|(n, _)| *n == name)?;
    let body = if hidden {
        format!(
            "<button id=open onclick=\"box.style.display=''\">open</button><button id=out onclick='window.t?.click()'>out</button><div id=box style='display:none'>{body}</div>"
        )
    } else {
        (*body).to_owned()
    };
    let kind = if name == "quirks" {
        ""
    } else {
        "<!doctype html>"
    };
    Some(format!("{kind}<title>{name}</title>{body}"))
}

/// Ten seconds without a sound. The page notes what the player reports.
pub(super) fn player() -> String {
    let mut sound = b"RIFF\xa4\x38\x01\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    sound.extend(b"\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x80\x38\x01\0");
    sound.resize(44 + 80_000, 0x80);
    let sound = STANDARD.encode(sound);
    format!(
        "<!doctype html><script>addEventListener('input', e => document.title += e.target.id + e.isTrusted)</script>\
         <audio id=a controls style='display:block;width:500px;height:60px' src='data:audio/wav;base64,{sound}'></audio>"
    )
}

impl Lab {
    /// What an agent gets for a click that the user has allowed.
    fn agent_click(&mut self, selector: &str) -> Result<Option<String>> {
        self.as_agent(Action::Click {
            selector: selector.into(),
        })
    }
    fn as_agent(&mut self, action: Action) -> Result<Option<String>> {
        let seen = self.check(Duration::from_secs(20))?;
        if let Some(reason) = seen.refusal(&action, false) {
            return Ok(Some(reason.into()));
        }
        self.press_as_agent(&action)
    }
    /// The second half of it, as if the check had seen nothing.
    fn press_as_agent(&mut self, action: &Action) -> Result<Option<String>> {
        let mut action = serde_json::to_value(action)?;
        action["free"] = true.into();
        let answer = self.action(&action)?;
        Ok(answer["error"].as_str().map(str::to_owned))
    }
}

pub(super) fn run(lab: &mut Lab) -> Result<()> {
    let long = Duration::from_secs(20);
    let mut names = std::collections::HashSet::new();
    for (name, _) in SWAPS.iter().chain(&OTHERS) {
        ensure!(names.insert(name), "two pages with the name {name}");
    }
    for (name, _) in SWAPS {
        for path in [format!("show/{name}"), format!("show/in/{name}")] {
            lab.open(&path)?;
            if path.contains("/in/") {
                let refused = lab.agent_click("#open")?;
                ensure!(refused.is_none(), "{path}: a closed box: {refused:?}");
            }
            let before = lab.page("return document.body.innerHTML")?;
            for _ in 0..2 {
                ensure!(lab.agent_click("#t")?.is_some(), "{path}: an agent's click");
            }
            // The field came up after the check.
            let click = Action::Click {
                selector: "#t".into(),
            };
            ensure!(
                lab.press_as_agent(&click)?.is_some(),
                "{path}: a late field"
            );
            ensure!(
                before == lab.page("return document.body.innerHTML")?,
                "{path}: changed"
            );

            // The user's own press, and then the password.
            lab.page("t.click()")?;
            lab.rest(Duration::from_millis(200));
            ensure!(lab.agent_click("#t")?.is_some(), "{path}: once it is shown");
            lab.enter(FIELD, "made-up-word")?;
            lab.closed(&path)?;
        }
    }

    // The box is closed, so an agent may click. That must not hide the password.
    for (name, _) in SWAPS {
        let path = format!("show/in/{name}");
        lab.open(&path)?;
        let refused = lab.agent_click("#out")?;
        ensure!(refused.is_none(), "{path}: from outside: {refused:?}");
        lab.rest(Duration::from_millis(200));
        lab.page("document.getElementById('open').click()")?;
        lab.enter(FIELD, "made-up-word")?;
        lab.closed(&format!("{path}, from outside"))?;
    }
    lab.open("show/in/plain")?;
    lab.page("document.getElementById('open').click()")?;
    lab.enter("z", "Spring plan")?;
    lab.quiet("a plain field beside a password field in a box")?;

    // The user is about to type, and the agent has a field of its own.
    lab.open("show/plain")?;
    lab.page("a.focus()")?;
    let fill = Action::Type {
        selector: "#z".into(),
        text: "hello".into(),
    };
    ensure!(lab.as_agent(fill.clone())?.is_some(), "an agent types");
    ensure!(
        lab.press_as_agent(&fill)?.is_some(),
        "an agent types beside a late field"
    );
    let now = lab.page("return document.activeElement.id + z.value")?;
    ensure!(now == "\"a\"", "the keyboard moved to {now}");
    // Where no password field is on show, it still may.
    lab.open("show/trap")?;
    ensure!(lab.as_agent(fill)?.is_none(), "an ordinary page");

    lab.open("show/r1")?;
    lab.enter("z", "made-up-word")?;
    lab.quiet("a field that says nothing")?;
    lab.page("t.click()")?;
    ensure!(lab.check(long)?.password, "a typed text as the default");
    for name in [
        "r2", "kennwort", "passord", "forgot", "textarea", "dots", "slow",
    ] {
        lab.open(&format!("show/{name}"))?;
        lab.enter("z", "made-up-word")?;
        if name == "slow" {
            lab.rest(Duration::from_millis(600));
        }
        lab.closed(name)?;
    }
    // The page hides the text itself, and the user shows it before they type.
    lab.open("show/undone")?;
    lab.page("t.click()")?;
    lab.enter("z", "made-up-word")?;
    lab.closed("a text that was hidden")?;
    for name in [
        "words", "pair", "twice", "several", "carousel", "modal", "shifted", "sunk", "greyed",
    ] {
        lab.open(&format!("show/{name}"))?;
        lab.check(long)?;
        lab.page("t.click()")?;
        lab.enter(FIELD, "made-up-word")?;
        lab.closed(name)?;
    }
    // The page hides the text itself until the user presses Show password.
    lab.open("show/undone")?;
    lab.page("z.focus(); t.click()")?;
    lab.enter("z", "made-up-word")?;
    lab.closed("a field that hid its text")?;
    // No agent has looked at the page before.
    lab.open("show/part")?;
    lab.page("t.click(); field.focus()")?;
    lab.enter("", "made-up-word")?;
    lab.closed("a field in a part of its own")?;
    // It comes with one press, and the next one follows at once.
    lab.open("show/part")?;
    lab.page("const n = document.body.appendChild(document.createElement('div')); n.onclick = () => { field = n.attachShadow({mode: 'open'}).appendChild(document.createElement('input')); field.type = 'password' }; n.click()")?;
    lab.page("t.click(); field.focus()")?;
    lab.enter("", "made-up-word")?;
    lab.closed("a part that came with the last press")?;
    lab.open("show/pressed")?;
    lab.page("t.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true})); t.click()")?;
    lab.enter("z", "made-up-word")?;
    lab.closed("a box that opens as the button goes down")?;
    // What a box hides is measured again after it has changed.
    lab.open("show/unfolds")?;
    lab.check(long)?;
    lab.page("f.style.height = 'auto'")?;
    lab.check(long)?;
    lab.page("t.click()")?;
    lab.enter("z", "made-up-word")?;
    lab.closed("a box that unfolds")?;
    lab.open("show/folds")?;
    lab.check(long)?;
    lab.enter("z", "m")?;
    lab.quiet("a field beside the password field")?;
    lab.page("f.style.height = '0'")?;
    lab.enter("", "ade-up-word")?;
    lab.closed("a box that folds while the user types")?;
    // Keys that only the page has pressed.
    lab.open("show/type")?;
    lab.page("z.dispatchEvent(new KeyboardEvent('keydown', {key: 'm', bubbles: true, composed: true})); z.value = 'm'")?;
    lab.rest(Duration::from_millis(700));
    lab.quiet("a key of the page's own")?;
    lab.open("show/mirror")?;
    lab.enter("z", "m")?;
    lab.closed("a field that hands each character on")?;

    for name in [
        "trap",
        "token",
        "list",
        "scroller",
        "shell",
        "wide",
        "sidelong",
        "sideways",
        "dialog",
        "stays",
        "joined",
        "reused",
        "scripts",
        "titled",
        "closed",
        "loading",
        "later",
        "cloak",
        "started",
        "early",
        "guest",
        "form",
        "trapped",
        "section",
        "workspace",
        "generated",
        "rows",
        "long",
        "onward",
        "columns",
        "off",
        "letters",
    ] {
        lab.open(&format!("show/{name}"))?;
        lab.page("window.t?.click()")?;
        lab.enter(FIELD, "Spring plan")?;
        lab.quiet(name)?;
        ensure!(!lab.check(long)?.password, "{name}");
    }
    lab.open("show/kept")?;
    lab.page("t.click(); r.firstChild.focus()")?;
    lab.enter("", "Spring plan")?;
    lab.quiet("a field that stays in a part of its own")?;
    lab.open("show/moved")?;
    lab.check(long)?;
    lab.page("n.style.height = 0")?;
    lab.check(long)?;
    lab.page("n.style.height = '300px'; b.remove(); c.innerHTML = '<input id=z>'")?;
    lab.enter("z", "Spring plan")?;
    lab.quiet("a place that the password field had left")?;
    lab.open("show/trap")?;
    ensure!(
        lab.check(long)?
            .refusal(
                &Action::Click {
                    selector: "#z".into()
                },
                false
            )
            .is_none(),
        "a hidden trap"
    );

    // The slider of a player is a field too, but nobody types there.
    lab.open("player")?;
    for _ in 0..200 {
        if lab.page("return a.readyState")? == "4" {
            break;
        }
        lab.rest(Duration::from_millis(50));
    }
    let view = lab.view.view.clone();
    view.setHidden(false);
    for x in [200., 300.] {
        view.mouseDown(&*fill::press(&view, fill::LEFT_DOWN, x, 40.)?);
        lab.rest(Duration::from_millis(100));
        view.mouseUp(&*fill::press(&view, fill::LEFT_UP, x, 40.)?);
        lab.rest(Duration::from_millis(100));
    }
    let heard = lab.page("return document.title")?;
    ensure!(heard.starts_with("\"atrue"), "no slider: {heard}");
    lab.quiet("a player")?;

    // The same word in the user's name does not make it the user's password.
    lab.open("show/same")?;
    lab.enter("z", "demo")?;
    let seen = lab.check(long)?;
    ensure!(seen.filled && !seen.password, "a demo login: {seen:?}");
    // It ends when the page takes the field away.
    lab.open("show/board")?;
    ensure!(lab.check(long)?.filled, "a demo login");
    lab.page("t.click()")?;
    ensure!(!lab.check(long)?.filled, "a demo login that is gone");

    // A page may click through a long list of its own.
    lab.open("second")?;
    let took = lab.page(
        "document.body.innerHTML = '<p><b><i>x</i></b></p>'.repeat(17000); \
         const all = [...document.querySelectorAll('i')].slice(0, 1000), from = performance.now(); \
         for (const at of all) at.click(); return performance.now() - from",
    )?;
    ensure!(took.parse::<f64>()? < 500., "slow clicks: {took} ms");

    // Many fields side by side, also deep inside a box that scrolls. A page that
    // takes a second gives an agent nothing. The first look waits for the page.
    let deep = "let d = document.body; for (let n = 0; n < 300; n++) d = d.appendChild(document.createElement('div')); \
                document.body.firstChild.style = 'height:200px;overflow:auto'";
    for (around, most) in [("const d = document.body", 150), (deep, 1000)] {
        lab.open("second")?;
        lab.page(&format!(
            "document.body.innerHTML = ''; {around}; d.innerHTML = '<input type=password>' + '<input value=x>'.repeat(4000)"
        ))?;
        let mut times = vec![];
        for _ in 0..4 {
            let start = Instant::now();
            lab.check(long)?;
            times.push(start.elapsed());
        }
        ensure!(
            times.iter().min() < Some(&Duration::from_millis(most)),
            "a slow check: {times:?}"
        );
    }
    Ok(())
}
