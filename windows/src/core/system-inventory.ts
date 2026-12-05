export interface InventoryObservation<T>{source:string;path:string|null;sha256:string|null;available:boolean;value:T|null;error:'unavailable'|'invalidData'|'limitExceeded'|null}
export interface SystemHostInventory{
 schemaVersion:1;kind:'systemHostInventory';petId:string;grantRevision:string;host:import('./bridge').RuntimeHealthHost;
 sampleStartedAt:number;observedAt:number;sampleDurationMs:number;
 distribution:InventoryObservation<{id:string;versionId:string|null;prettyName:string|null}>;
 kernelType:InventoryObservation<string>;kernelRelease:InventoryObservation<string>;
 distributionManagement:'externalObserved';kernelManagement:'dynamicObserved';desiredState:'unknownNotCompared';trust:'untrustedObservedData';
 maxSourceBytes:8451;maxResultBytes:8192;inferenceUsed:false;limitations:string[];
}
export interface SystemRpmInventory {
 schemaVersion:1;
 kind:'systemRpmInventory';
 petId:string;
 grantRevision:string;
 host:import('./bridge').RuntimeHealthHost;
 source:'rpmdb';
 sourcePath:string;
 sampleStartedAt:number;
 observedAt:number;
 complete:boolean;
 packages:Array<{name:string;outcome:{status:'observed';versions:Array<{epoch:number;version:string;release:string;architecture:string}>;sha256:string}|{status:'unavailable'|'invalidData'}}>;
 management:'externalObserved';
 desiredState:'unknownNotCompared';
 inferenceUsed:false;
}

export const rpmPackageName=(name:string)=>/^[A-Za-z0-9][A-Za-z0-9._+-]{0,95}$/.test(name);

export function rpmInventoryRows(snapshot:SystemRpmInventory){
 return snapshot.packages.map(({name,outcome})=>{
  if(outcome.status==='observed'){
   const versions=outcome.versions.map(v=>`${v.epoch?v.epoch+':':''}${v.version}-${v.release} (${v.architecture})`);
   return name+' · '+versions.join(', ');
  }
  return name+' · '+(outcome.status==='invalidData'?'resultado inválido':'versão por confirmar');
 });
}
