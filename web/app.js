const state = { id: null, params: { temp:0,tint:0,exposure:0,contrast:0,highlights:0,shadows:0,whites:0,blacks:0,texture:0,clarity:0,dehaze:0,vibrance:0,saturation:0 } };
const sliderDefs = [
  ['temp',-50,50,1],['tint',-50,50,1],['exposure',-2,2,0.05],['contrast',-50,50,1],['highlights',-50,50,1],['shadows',-50,50,1],['whites',-50,50,1],['blacks',-50,50,1],['texture',-50,50,1],['clarity',-50,50,1],['dehaze',-50,50,1],['vibrance',-50,50,1],['saturation',-50,50,1]
];

const slidersDiv = document.getElementById('sliders');
function makeSlider([name,min,max,step]) {
  const wrap=document.createElement('div');
  const label=document.createElement('label');
  const spanName=document.createElement('span'); spanName.textContent=name; spanName.className='param-name';
  const valSpan=document.createElement('span'); valSpan.textContent='0'; valSpan.className='param-value';
  label.appendChild(spanName); label.appendChild(valSpan);
  const input=document.createElement('input');
  input.type='range'; input.min=min; input.max=max; input.step=step; input.value=0;
  input.oninput=()=>{ state.params[name]=parseFloat(input.value); valSpan.textContent=input.value; markDirty(); };
  wrap.appendChild(label); wrap.appendChild(input); slidersDiv.appendChild(wrap);
}
sliderDefs.forEach(makeSlider);

const profilesDiv=document.getElementById('profiles');
fetch('/api/profiles').then(r=>r.json()).then(d=>{ d.profiles.forEach(p=>{ const btn=document.createElement('button'); btn.textContent=p.name; btn.onclick=()=>{ applyProfile(p); }; profilesDiv.appendChild(btn); }); });
function applyProfile(p){
  for(const k of Object.keys(state.params)){
    if(k in p) {
      state.params[k]=p[k];
      const slider=[...slidersDiv.querySelectorAll('div')].find(div=>div.querySelector('.param-name')?.textContent===k);
      if(slider){ const range=slider.querySelector('input'); const valSpan=slider.querySelector('.param-value'); range.value=p[k]; valSpan.textContent=p[k]; }
    }
  }
  markDirty();
}

let dirty=false; function markDirty(){ if(!state.id) return; dirty=true; applyBtn.disabled=false; }

async function apply(){
  if(!state.id || !dirty) return;
  dirty=false;
  applyBtn.disabled=true;
  showOverlay(true);
  const t0=performance.now();
  try {
    const resp= await fetch('/api/apply',{ method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ id: state.id, params: state.params }) });
    if(!resp.ok){ console.error('apply failed', resp.status); return; }
    const data= await resp.json();
    const preview=document.getElementById('preview');
    preview.src='data:image/jpeg;base64,'+data.jpeg_base64;
    document.getElementById('time').textContent=data.ms.toFixed(1)+' ms';
    console.log('apply', performance.now()-t0, 'ms total');
  } finally { showOverlay(false); }
}

const fileInput=document.getElementById('file'); fileInput.onchange= async ()=>{ const f=fileInput.files[0]; if(!f) return; await uploadFile(f); };

function arrayBufferToBase64(buf){
  // Avoid spreading huge arrays (stack overflow) by chunking
  const bytes = new Uint8Array(buf);
  const chunk = 0x8000; // 32KB
  let binary = '';
  for(let i=0;i<bytes.length;i+=chunk){
    const sub = bytes.subarray(i, i+chunk);
    // Using fromCharCode with apply on small chunk is safe
    binary += String.fromCharCode.apply(null, sub);
  }
  return btoa(binary);
}

async function uploadFile(f){
  try {
    const MAX_BYTES = 40 * 1024 * 1024; // 40MB safety limit
    if(f.size > MAX_BYTES){
      alert('Файл слишком большой (>' + (MAX_BYTES/1024/1024) + 'MB)');
      return;
    }
    const buf= await f.arrayBuffer();
    const useBinary = f.size > 5*1024*1024; // >5MB use binary endpoint
    const b64= useBinary ? null : arrayBufferToBase64(buf);
    // show original using object URL (faster, no base64 overhead)
    const orig=document.getElementById('orig');
    if(orig.dataset.url){ URL.revokeObjectURL(orig.dataset.url); }
    const url = URL.createObjectURL(f);
    orig.src = url; orig.dataset.url = url;
    document.getElementById('preview').src='';
    let up;
    if(useBinary){
      up = await fetch('/api/upload_bin',{ method:'POST', body: buf });
    } else {
      up = await fetch('/api/upload',{method:'POST', headers:{'Content-Type':'application/json'}, body: JSON.stringify({ data_base64: b64 })});
    }
    if(!up.ok){ alert('upload failed'); return; }
    const info= await up.json();
  state.id=info.id;
  markDirty();
  } catch(e){
    console.error('upload error', e);
    alert('Ошибка загрузки: '+ e.message);
  }
}

// placeholders
document.getElementById('orig').alt='Original image will appear here';
document.getElementById('preview').alt='Enhanced image will appear here';

// drag & drop support
document.addEventListener('dragover', e=>{ e.preventDefault(); });
document.addEventListener('drop', e=>{ e.preventDefault(); if(e.dataTransfer.files.length){ uploadFile(e.dataTransfer.files[0]); }});

function showOverlay(on){ document.getElementById('overlay').style.display = on? 'flex':'none'; }
const applyBtn=document.getElementById('apply');
applyBtn.disabled=true;
applyBtn.onclick=()=> apply();
